//! The countryside plan over a window plus its margin: what every square is
//! (water, road, lane, compound or field) and the list of fields.

use crate::compounds::{self, Compound, CompoundKind};
use crate::fields::Field;
use crate::geom::{h2, Grid, Sq, CELL_SQUARES, SQUARE_M};
use crate::input::{FieldInputs, RoadClass, TerrainSample};
use crate::linear::{self, Line, RoadNet, MAX_LANE_SQ};
use crate::partition::{Partition, PartitionInputs, FIELD_SPAN};
use rayon::prelude::*;

/// Margin around the window, in squares: every field touching the window
/// grown by the hedgerow-tree lattice lies wholly inside it.
pub const MARGIN: i64 = FIELD_SPAN + 20;
/// Smallest parcel kept as a field; smaller slivers become rough corners.
pub const MIN_FIELD_SQ: usize = 320;
/// Narrowest mean width (twice area over perimeter) of a parcel kept as a
/// field, squares: thinner slivers between a road and a field edge are
/// left as rough verge.
pub const MIN_FIELD_WIDTH: f64 = 4.5;

/// What a square is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cover {
    /// Not claimed by any site: rough grass.
    Wild,
    /// River or lake.
    Water,
    /// A road carriageway.
    Road(RoadClass),
    /// A farm lane.
    Lane,
    /// Part of compound `i`.
    Compound(u32),
    /// Part of field `i`.
    Field(u32),
    /// A sliver too small to farm: scrub.
    Rough,
    /// A settlement's built-up core, left for the town generator.
    Built,
    /// Open ground kept clear around an unwalled compound (mill yard,
    /// quarry, mine), so field walls stand off its workings.
    Apron,
}

/// A window's plan.
pub struct Plan {
    /// Seed.
    pub seed: u64,
    /// Window rectangle in global squares: x0, y0, width, height.
    pub win: (i64, i64, i64, i64),
    /// Cover over the window plus [`MARGIN`].
    pub cover: Grid<Cover>,
    /// Terrain at square centres over the same area.
    pub terrain: Grid<TerrainSample>,
    /// Fields.
    pub fields: Vec<Field>,
    /// Compounds within lane reach of the area.
    pub compounds: Vec<Compound>,
    /// Lanes from compounds to roads, indexed like `compounds`.
    pub lanes: Vec<Option<Line>>,
    /// The field partition (one site per field of the hierarchy).
    pub partition: Partition,
    /// Settlement centres in world metres.
    pub settlements: Vec<[f64; 2]>,
    /// Squares the partition was asked to locate (the plan's cost).
    pub located: usize,
}

impl Plan {
    /// Builds the plan of a window.
    #[must_use]
    pub fn build(inputs: &FieldInputs<'_>, win: (i64, i64, i64, i64), seed: u64) -> Self {
        let (x0, y0) = (win.0 - MARGIN, win.1 - MARGIN);
        let (w, h) = (win.2 + 2 * MARGIN, win.3 + 2 * MARGIN);
        let (source, barrier) = (inputs.terrain, inputs.barrier_water);
        let mut terrain = Grid::new(x0, y0, w, h, TerrainSample::default());
        fill(&mut terrain, |m, _| source.sample(m[0], m[1]));
        let mut cover = Grid::new(x0, y0, w, h, Cover::Wild);
        fill(&mut cover, |m, i| {
            let wet = match barrier {
                Some(f) => f(m[0], m[1]),
                None => terrain.data[i].water_depth_m > 0.0,
            };
            if wet {
                Cover::Water
            } else {
                Cover::Wild
            }
        });
        let net = RoadNet::new(inputs.roads);
        #[allow(clippy::cast_possible_truncation)] // a constant 960
        let reach = MAX_LANE_SQ as i64 + CELL_SQUARES;
        let cells = (
            (x0 - reach).div_euclid(CELL_SQUARES),
            (y0 - reach).div_euclid(CELL_SQUARES),
            (x0 + w + reach).div_euclid(CELL_SQUARES) + 1,
            (y0 + h + reach).div_euclid(CELL_SQUARES) + 1,
        );
        let compounds = compounds::enumerate(inputs, &net, seed, cells);
        claim_compounds(&mut cover, &compounds);
        let mut roads = Grid::new(x0, y0, w, h, None);
        net.rasterize(&mut roads);
        for (c, r) in cover.data.iter_mut().zip(&roads.data) {
            if let (Cover::Wild, Some(class)) = (*c, r) {
                *c = Cover::Road(*class);
            }
        }
        let lanes: Vec<Option<Line>> = compounds
            .iter()
            .map(|c| c.lane_start.and_then(|s| linear::lane(&net, s, c.lane_out)))
            .collect();
        for lane in lanes.iter().flatten() {
            cover_wild(&mut cover, lane, Cover::Lane);
        }
        aprons(&mut cover, &compounds);
        reserve_cores(&mut cover, inputs);
        let partition = Partition::new(&PartitionInputs::from(inputs), seed, cover.rect());
        // Only the fields the window can see (review 3.5-14: the whole
        // margin was located, 128 times the window).
        let (parcels, located) = crate::flood::fields_seen(&cover, &partition, win);
        let fields = lay_fields(inputs, seed, &partition, &parcels, &mut cover);
        Self {
            seed,
            win,
            cover,
            terrain,
            fields,
            compounds,
            lanes,
            partition,
            settlements: inputs.settlements.iter().map(|s| [s.x_m, s.y_m]).collect(),
            located,
        }
    }

    /// Cover of a square (`Wild` off the plan).
    #[must_use]
    pub fn at(&self, s: Sq) -> Cover {
        self.cover.get(s).copied().unwrap_or(Cover::Wild)
    }

    /// The field at a square, if any.
    #[must_use]
    pub fn field_at(&self, s: Sq) -> Option<(usize, &Field)> {
        match self.at(s) {
            Cover::Field(i) => {
                let i = usize::try_from(i).ok()?;
                self.fields.get(i).map(|f| (i, f))
            }
            _ => None,
        }
    }

    /// Whether a square lies inside the window.
    #[must_use]
    pub fn in_window(&self, s: Sq) -> bool {
        let (x0, y0, w, h) = self.win;
        s.x >= x0 && s.y >= y0 && s.x < x0 + w && s.y < y0 + h
    }
}

/// Fills a grid with `value` of each square's centre in world metres and
/// its index. Samples are independent, so they run in parallel (goal 50).
fn fill<T: Clone + Send + Sync>(grid: &mut Grid<T>, value: impl Fn([f64; 2], usize) -> T + Sync) {
    let mut data = std::mem::take(&mut grid.data);
    data.par_iter_mut()
        .enumerate()
        .for_each(|(i, slot)| *slot = value(grid.square_at(i).centre_m(), i));
    grid.data = data;
}

/// Marks the still-unclaimed squares of a band as `tag`.
fn cover_wild(cover: &mut Grid<Cover>, band: &Line, tag: Cover) {
    band.for_each_square(cover.rect(), |s| {
        if cover.get(s) == Some(&Cover::Wild) {
            cover.set(s, tag);
        }
    });
}

/// Marks the compounds' squares, the first compound keeping a square two
/// claim; water stays water except where a compound holds its own (a leat).
fn claim_compounds(cover: &mut Grid<Cover>, compounds: &[Compound]) {
    for (i, c) in compounds.iter().enumerate() {
        let tag = Cover::Compound(u32::try_from(i).unwrap_or(u32::MAX));
        for (s, cs) in &c.squares {
            match cover.get(*s) {
                Some(Cover::Water) if cs.water_ft == 0 => {}
                Some(Cover::Compound(_)) | None => {}
                Some(_) => cover.set(*s, tag),
            }
        }
    }
}

/// Turns the parcels (a partition site and its squares, row-major) into
/// fields and marks their squares; slivers become rough corners.
fn lay_fields(
    inputs: &FieldInputs<'_>,
    seed: u64,
    partition: &Partition,
    parcels: &[(usize, Vec<Sq>)],
    cover: &mut Grid<Cover>,
) -> Vec<Field> {
    let mut fields = Vec::new();
    for (site, members) in parcels {
        if members.len() < MIN_FIELD_SQ || thin(members) {
            for m in members {
                cover.set(*m, Cover::Rough);
            }
            continue;
        }
        let st = &partition.sites[*site];
        let first = members[0];
        let mut sum = [0.0, 0.0];
        let tag = Cover::Field(u32::try_from(fields.len()).unwrap_or(u32::MAX));
        for m in members {
            let c = m.centre();
            sum[0] += c[0];
            sum[1] += c[1];
            cover.set(*m, tag);
        }
        let squares = u32::try_from(members.len()).unwrap_or(u32::MAX);
        fields.push(Field {
            id: h2(seed, 0x1D, first.x, first.y) & ((1 << 53) - 1),
            kind: st.kind,
            crop: st.crop,
            kit: crate::boundary::kit_for(inputs, st.kind, st.slope, squares),
            squares,
            first,
            sum,
            site: *site,
        });
    }
    fields
}

/// Whether a parcel is a sliver: mean width (twice its area over its
/// perimeter) below [`MIN_FIELD_WIDTH`]. `members` is a whole component in
/// row-major order.
fn thin(members: &[Sq]) -> bool {
    let mut perimeter = 0_usize;
    for m in members {
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let n = m.offset(dx, dy);
            if members
                .binary_search_by_key(&(n.y, n.x), |q| (q.y, q.x))
                .is_err()
            {
                perimeter += 1;
            }
        }
    }
    #[allow(clippy::cast_precision_loss)] // square counts
    let width = 2.0 * members.len() as f64 / perimeter.max(1) as f64;
    width < MIN_FIELD_WIDTH
}

/// Marks each settlement's built-up ground, which fields never enter: the
/// plans' own footprints when the caller knows them, else a disc sized by
/// population.
fn reserve_cores(cover: &mut Grid<Cover>, inputs: &FieldInputs<'_>) {
    if let Some(core) = inputs.cores {
        for i in 0..cover.data.len() {
            let s = cover.square_at(i);
            if cover.data[i] == Cover::Wild && core(s.x, s.y) {
                cover.data[i] = Cover::Built;
            }
        }
        return;
    }
    for s in inputs.settlements {
        let disc = Line {
            pts: vec![[s.x_m / SQUARE_M, s.y_m / SQUARE_M]],
            half: s.core_radius_m() / SQUARE_M,
        };
        cover_wild(cover, &disc, Cover::Built);
    }
}

/// Clearance around unwalled compounds, in squares.
fn apron_radius(kind: CompoundKind) -> i64 {
    match kind {
        CompoundKind::Farmstead => 0,
        CompoundKind::Mill => 2,
        CompoundKind::Mine | CompoundKind::Quarry => 5,
    }
}

/// Marks the apron of every unwalled compound on still-unclaimed squares.
fn aprons(cover: &mut Grid<Cover>, compounds: &[Compound]) {
    for c in compounds.iter().filter(|c| !c.walled) {
        let r = apron_radius(c.kind);
        for s in c.squares.keys() {
            for dy in -r..=r {
                for dx in -r..=r {
                    let q = s.offset(dx, dy);
                    if dx * dx + dy * dy <= r * r && cover.get(q) == Some(&Cover::Wild) {
                        cover.set(q, Cover::Apron);
                    }
                }
            }
        }
    }
}
