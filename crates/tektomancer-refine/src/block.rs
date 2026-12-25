//! The per-block pipeline: gather, physical fields, fixed features, fixed
//! borders, WFC ground, scatter and rules.

use crate::borders::{corner_star, solve_line, LineCorner, Star, StarCorner};
use crate::classes::{Class, Mask, COUNT};
use crate::context::{Ctx, N};
use crate::error::RefineError;
use crate::fixed::{classify, vertex_masks, Fixed};
use crate::grid::{span, Grid};
use crate::prior::{Ground, Prior, SHARPNESS};
use crate::rules::{CoverRule, SquareRules};
use crate::scatter::{scatter, Item, Kind};
use crate::shape::{shapes, Shape};
use crate::source::{CellKey, Source};
use crate::terrain::{physical, slopes, Phys, Water};
use crate::tiles::{dominant_land, Corners};
use crate::trails::{trails, Trails, Way, TRAIL};
use crate::wfc::{solve, Problem};
use std::collections::BTreeSet;
use tektomancer_core::water::PanKind;

/// Squares per block side.
pub const SIDE: usize = 64;
/// Physical-grid margin around the block: the landform reads
/// [`crate::shape::REACH`] squares beyond the scatter halo, and slopes at
/// the grid's own rim are one-sided, so they stay out of reach.
const MARGIN: usize = 8;
/// Metres per foot.
const FOOT_M: f64 = 0.3048;
/// Deepest water still waded rather than swum, feet: under 5 ft is
/// shallow, 5 ft or more is deep (canonical convention I15).
pub const WADE_FT: u8 = 4;

/// One refined 64 × 64 block.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// The block's cell.
    pub cell: CellKey,
    /// Global square of the block's top-left square.
    pub origin: (i64, i64),
    /// Ground key per square, row-major.
    pub ground: Vec<&'static str>,
    /// Elevation in feet on 5-ft steps.
    pub elevation_ft: Vec<i16>,
    /// Water depth in feet.
    pub depth_ft: Vec<u8>,
    /// Climate dryness per square, `0..=255` ([`crate::biome::arid`]
    /// interpolated between cell centres): the compositor's dry-grass tint.
    pub dryness: Vec<u8>,
    /// Pre-WFC decision per square.
    pub fixed: Vec<Fixed>,
    /// Corner classes, 65 × 65 row-major.
    pub corners: Vec<Class>,
    /// Placements anchored inside the block, global coordinates.
    pub items: Vec<Item>,
    /// Elevation and depth for the one-square ring around the block
    /// (squares -1..=64), as the neighbours will compute them.
    pub halo: Grid<(i16, u8)>,
    /// Rules per square.
    pub rules: Vec<SquareRules>,
    /// Whether the WFC or a border fell back to the relaxed fill.
    pub relaxed: bool,
    /// WFC attempts used.
    pub attempts: u8,
    /// Local WFC repairs.
    pub repairs: u32,
}

/// Quantises metres to feet on 5-ft contour steps.
#[must_use]
pub fn contour_ft(m: f64) -> i16 {
    let steps = (m / FOOT_M / 5.0 + 0.5).floor().clamp(-6_000.0, 6_000.0);
    #[allow(clippy::cast_possible_truncation)]
    let ft = steps as i16 * 5;
    ft
}

/// A global square coordinate snapped to 1/64 square, the grid the layout
/// stores placements on (`output::fixed64` of the local coordinate gives the
/// same value, since block origins are whole squares).
#[must_use]
pub fn snap64(v: f64) -> f64 {
    (v * 64.0).round() / 64.0
}

/// Water depth in whole feet, rounded, at least one for any water (logic/09
/// §linear-features; the old ceiling made 4.1 ft of water 5 ft, swum).
#[must_use]
pub fn depth_ft(p: &Phys) -> u8 {
    if p.water == Water::Dry {
        return 0;
    }
    let ft = (p.depth_m / FOOT_M + 0.5).floor().clamp(1.0, 255.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let d = ft as u8;
    d
}

fn vertex_scores(
    ctx: &Ctx,
    prior: &Prior,
    (phys, shape): (&Grid<Phys>, &Grid<Shape>),
    mask: Mask,
    x: i64,
    y: i64,
) -> [f64; COUNT] {
    let corners = [(x - 1, y - 1), (x, y - 1), (x - 1, y), (x, y)];
    let around = corners.map(|(a, b)| *phys.clamped(a, b));
    let forms = corners.map(|(a, b)| *shape.clamped(a, b));
    let local = if crate::square_signals::applies(ctx) {
        let e = crate::ecology::eco(ctx, &around[3], forms[3], x as f64, y as f64);
        crate::square_signals::Local {
            strand: around
                .iter()
                .map(|p| crate::square_signals::strand(ctx, p))
                .fold(0.0, f64::max),
            canopy: crate::density::woods(ctx, &e, x as f64, y as f64).canopy,
        }
    } else {
        crate::square_signals::Local::CELL
    };
    let ground = Ground {
        slope: around.iter().map(|p| p.slope_deg).sum::<f64>() / 4.0,
        north: around.iter().map(|p| p.north).sum::<f64>() / 4.0,
        river_d: around
            .iter()
            .map(|p| p.river_d)
            .fold(f64::INFINITY, f64::min),
        shape: Shape {
            hollow: forms.iter().map(|f| f.hollow).sum::<f64>() / 4.0,
            talus: forms.iter().map(|f| f.talus).sum::<f64>() / 4.0,
        },
        local,
    };
    let mut s = prior.scores(ctx, x as f64, y as f64, &ground);
    let water = Class::Water.bit();
    if mask & water != 0 && mask != water {
        // A bank corner: favour the bank classes so the margin shows.
        for (i, v) in s.iter_mut().enumerate() {
            if i != Class::Water.index() && mask & (1 << i) != 0 {
                *v = v.max(-2.0) + 1.2;
            }
        }
    }
    let crag = Class::Cliff.bit() | Class::Rock.bit() | Class::Scree.bit();
    if mask & !crag == 0 {
        s[Class::Cliff.index()] += 1.5;
    }
    s
}

/// The corner lattice of a block: what each corner may be and how well each
/// class suits it.
struct Lattice {
    masks: Grid<Mask>,
    scores: Grid<[f64; COUNT]>,
}

/// The solved classes along the block's four sides, their ends included.
struct Borders {
    north: Vec<Class>,
    south: Vec<Class>,
    west: Vec<Class>,
    east: Vec<Class>,
    /// Whether a side fell back to the relaxed fill.
    relaxed: bool,
}

impl Borders {
    /// The class of corner `(i, j)` when it lies on a side.
    fn at(&self, i: usize, j: usize) -> Option<Class> {
        if j == 0 {
            Some(self.north[i])
        } else if j == SIDE {
            Some(self.south[i])
        } else if i == 0 {
            Some(self.west[j])
        } else if i == SIDE {
            Some(self.east[j])
        } else {
            None
        }
    }
}

impl Lattice {
    fn line(&self, pts: &[(i64, i64)], horizontal: bool) -> Vec<LineCorner> {
        pts.iter()
            .map(|&(x, y)| {
                let (a, b) = if horizontal {
                    ((x, y - 1), (x, y + 1))
                } else {
                    ((x - 1, y), (x + 1, y))
                };
                let sc = self.scores.clamped(x, y);
                LineCorner {
                    mask: *self.masks.clamped(x, y),
                    side_a: *self.masks.clamped(a.0, a.1),
                    side_b: *self.masks.clamped(b.0, b.1),
                    cost: sc.map(|v| -SHARPNESS * v),
                }
            })
            .collect()
    }

    /// The block corner at vertex `(x, y)` solved with its four arms
    /// ([`corner_star`]); every block meeting there gets the same star.
    fn star(&self, x: i64, y: i64) -> Star {
        let at = |dx: i64, dy: i64| StarCorner {
            mask: *self.masks.clamped(x + dx, y + dy),
            cost: self.scores.clamped(x + dx, y + dy).map(|v| -SHARPNESS * v),
        };
        let diag = |dx: i64, dy: i64| *self.masks.clamped(x + dx, y + dy);
        corner_star(
            at(0, 0),
            [at(0, -1), at(1, 0), at(0, 1), at(-1, 0)],
            [diag(1, -1), diag(1, 1), diag(-1, 1), diag(-1, -1)],
        )
    }

    /// Solves the borders of the block at `(x0, y0)`: its corners with their
    /// arms first (one star per corner, shared by the four blocks there),
    /// then each side between the stars at its ends, always in increasing
    /// order.
    fn borders(&self, x0: i64, y0: i64) -> Borders {
        let n = span(SIDE);
        let star = |dx: i64, dy: i64| self.star(x0 + dx * n, y0 + dy * n);
        let (nw, ne, sw, se) = (star(0, 0), star(1, 0), star(0, 1), star(1, 1));
        let row = |y: i64| (0..=n).map(|i| (x0 + i, y)).collect::<Vec<_>>();
        let col = |x: i64| (0..=n).map(|j| (x, y0 + j)).collect::<Vec<_>>();
        // Arms: 0 north, 1 east, 2 south, 3 west.
        let side = |pts: &[(i64, i64)], horizontal: bool, a: &Star, b: &Star| {
            let mut line = self.line(pts, horizontal);
            // Along the side: the arm leaving the first star, the arm
            // entering the last. Across it (side a, side b): the
            // perpendicular arms.
            let (from, to, sa, sb) = if horizontal {
                (1, 3, 0, 2)
            } else {
                (2, 0, 3, 1)
            };
            let last = line.len() - 1;
            line[1].mask = a.arms[from].bit();
            line[last - 1].mask = b.arms[to].bit();
            line[0].side_a = a.arms[sa].bit();
            line[0].side_b = a.arms[sb].bit();
            line[last].side_a = b.arms[sa].bit();
            line[last].side_b = b.arms[sb].bit();
            solve_line(&line, a.centre, b.centre)
        };
        let (north, ok_n) = side(&row(y0), true, &nw, &ne);
        let (south, ok_s) = side(&row(y0 + n), true, &sw, &se);
        let (west, ok_w) = side(&col(x0), false, &nw, &sw);
        let (east, ok_e) = side(&col(x0 + n), false, &ne, &se);
        Borders {
            north,
            south,
            west,
            east,
            relaxed: !(ok_n && ok_s && ok_w && ok_e),
        }
    }

    /// The fill of the block at `(x0, y0)` inside its `borders`.
    fn problem(
        &self,
        (x0, y0): (i64, i64),
        borders: &Borders,
        seed: u64,
        cell: CellKey,
    ) -> Problem {
        let n = SIDE + 1;
        let corners = (0..n).flat_map(|j| (0..n).map(move |i| (i, j)));
        let (masks, weights) = corners
            .map(|(i, j)| {
                let (x, y) = (x0 + span(i), y0 + span(j));
                let mask = match borders.at(i, j) {
                    Some(c) => c.bit(),
                    None => *self.masks.clamped(x, y),
                };
                #[allow(clippy::cast_possible_truncation)]
                let weight = |s: f64| crate::math::exp(SHARPNESS * s) as f32;
                (mask, self.scores.clamped(x, y).map(weight))
            })
            .unzip();
        Problem {
            n,
            masks,
            weights,
            seed,
            key: (cell.x, cell.y),
        }
    }
}

/// The ground key of square `(x, y)`: its fixed feature, else a trail, a
/// playa floor or the land its four `corners` share.
fn ground_key(
    ctx: &Ctx,
    ways: &Trails,
    fixed: Fixed,
    corners: Corners,
    depth: u8,
    (x, y): (i64, i64),
) -> &'static str {
    match fixed {
        Fixed::Water if depth > WADE_FT => "water_deep",
        Fixed::Water => "water_shallow",
        Fixed::Cliff => Class::Cliff.ground_key(),
        Fixed::Shore(k) => k.ground_key(),
        Fixed::Open if depth == 0 && ways.at(x, y) != Way::None => TRAIL,
        // logic/09 §arid basins (recipe 7): dry playa floors are salt crust
        // with mudflat margins; nothing grows there.
        Fixed::Open => match ctx.pan_square(x as f64 + 0.5, y as f64 + 0.5) {
            Some(PanKind::SaltCrust) => "salt_crust",
            Some(PanKind::Mudflat) => "mudflat",
            None => dominant_land(corners).unwrap_or(Class::Mud).ground_key(),
        },
    }
}

/// Everything scattered in and just around the block at `(x0, y0)`.
fn scattered(
    ctx: &Ctx,
    phys: &Grid<Phys>,
    shape: &Grid<Shape>,
    ways: &Trails,
    (x0, y0): (f64, f64),
) -> Vec<Item> {
    let around = (x0 - 2.0, y0 - 2.0, x0 + 66.0, y0 + 66.0);
    let mut all = scatter(ctx, phys, shape, ways, around);
    // Bare playa: no plants or rocks on salt crust and mudflat.
    all.retain(|it| ctx.pan_square(it.x, it.y).is_none());
    // Snap to the layout's 1/64 square before anything reads a position, so
    // the rules, the window filter and the placement agree on an item's
    // square (review 3.4-10: 1.58 % of items shifted a square).
    for it in &mut all {
        it.x = snap64(it.x);
        it.y = snap64(it.y);
    }
    all
}

/// Refines the block of `cell`.
///
/// # Errors
/// A world layer failed to read.
pub fn refine(src: &dyn Source, cell: CellKey) -> Result<Block, RefineError> {
    let ctx = Ctx::gather(src, cell)?;
    let (x0, y0) = (cell.x * N, cell.y * N);
    let pieces = crate::rivers::pieces(&ctx);
    let m = span(MARGIN);
    let mut phys = physical(&ctx, &pieces, x0 - m, y0 - m, SIDE + 2 * MARGIN);
    slopes(&mut phys);
    let shape = shapes(&phys, x0 - 2, y0 - 2, SIDE + 4);
    let ways = trails(&ctx);

    let fixed = Grid::from_fn(x0 - 2, y0 - 2, SIDE + 4, SIDE + 4, |x, y| {
        classify(&ctx, x, y, phys.clamped(x, y))
    });
    let masks = vertex_masks(&fixed);
    let prior = Prior::new(&ctx);
    let scores = Grid::from_fn(x0 - 1, y0 - 1, SIDE + 3, SIDE + 3, |x, y| {
        vertex_scores(&ctx, &prior, (&phys, &shape), *masks.clamped(x, y), x, y)
    });
    let lattice = Lattice { masks, scores };
    let borders = lattice.borders(x0, y0);
    let sol = solve(&lattice.problem((x0, y0), &borders, ctx.seed, cell));

    let mut block = Block {
        cell,
        origin: (x0, y0),
        ground: Vec::with_capacity(SIDE * SIDE),
        elevation_ft: Vec::with_capacity(SIDE * SIDE),
        depth_ft: Vec::with_capacity(SIDE * SIDE),
        dryness: Vec::with_capacity(SIDE * SIDE),
        fixed: Vec::with_capacity(SIDE * SIDE),
        corners: sol.classes,
        items: Vec::new(),
        halo: Grid::from_fn(x0 - 1, y0 - 1, SIDE + 2, SIDE + 2, |x, y| {
            let p = phys.clamped(x, y);
            (contour_ft(p.elev_m), depth_ft(p))
        }),
        rules: Vec::new(),
        relaxed: sol.relaxed || borders.relaxed,
        attempts: sol.attempts,
        repairs: sol.repairs,
    };
    let row = SIDE + 1;
    for j in 0..SIDE {
        for i in 0..SIDE {
            let (x, y) = (x0 + span(i), y0 + span(j));
            let p = phys.clamped(x, y);
            let f = fixed.clamped(x, y).fixed;
            let nw = j * row + i;
            let c = [nw, nw + 1, nw + row + 1, nw + row].map(|k| block.corners[k]);
            let d = depth_ft(p);
            block.ground.push(ground_key(&ctx, &ways, f, c, d, (x, y)));
            block.elevation_ft.push(contour_ft(p.elev_m));
            block.depth_ft.push(d);
            block.dryness.push(dryness(&ctx, x, y));
            block.fixed.push(f);
        }
    }
    let (x0, y0) = (x0 as f64, y0 as f64);
    let all = scattered(&ctx, &phys, &shape, &ways, (x0, y0));
    let illegal: BTreeSet<usize> = sol.illegal.iter().copied().collect();
    block.rules = crate::output::square_rules(&block, &all, &illegal);
    block.items = all
        .into_iter()
        .filter(|it| it.x >= x0 && it.x < x0 + 64.0 && it.y >= y0 && it.y < y0 + 64.0)
        .collect();
    Ok(block)
}

/// Climate dryness of square `(x, y)` on the layout's `0..=255` scale.
#[allow(clippy::cast_precision_loss)] // square coordinates are small
fn dryness(ctx: &Ctx, x: i64, y: i64) -> u8 {
    let d = ctx.bilinear(x as f64 + 0.5, y as f64 + 0.5, |c, _| crate::biome::arid(c));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let q = (d.clamp(0.0, 1.0) * 255.0).round() as u8;
    q
}

/// Whether ground or water makes a square difficult terrain.
#[must_use]
pub fn difficult_ground(key: &str, depth: u8) -> bool {
    (depth > 0 && depth <= WADE_FT)
        || matches!(
            key,
            "scree" | "mud" | "mudflat" | "marsh" | "reed_bed" | "snow" | "ice" | "scrub" | "cliff"
        )
}

/// Cover and difficulty an item grants.
#[must_use]
pub const fn item_rules(kind: Kind) -> (CoverRule, bool) {
    match kind {
        Kind::Outcrop => (CoverRule::Total, false),
        Kind::TreeLarge | Kind::Boulder => (CoverRule::ThreeQuarters, false),
        Kind::TreeSmall | Kind::Rock => (CoverRule::Half, false),
        Kind::Log => (CoverRule::Half, true),
        Kind::Undergrowth => (CoverRule::None, true),
        Kind::Reeds | Kind::Lilies | Kind::Low => (CoverRule::None, false),
    }
}
