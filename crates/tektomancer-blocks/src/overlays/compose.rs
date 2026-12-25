//! Laying one overlay layer onto a window: which squares it claims, then
//! the ground, walls, placements and lights that come with them.

use super::{OverlayLayer, Owner};
use crate::crop::{snap, snap_positions};
use crate::BlocksError;
use std::collections::BTreeMap;
use tektomancer_scene::{RulesCell, RulesSidecar};
use tektomancer_tactical::layout::{AssetRef, EdgeAxis, Placement, TacticalLayout};

/// Deepest base water, feet, a town may build over in its own footprint
/// (quays and made ground over a shore or marsh fringe).
const MADE_GROUND_FT: u8 = 1;
/// Deepest base water, feet, a way fills to build over dry: a gravel bar
/// at a river's edge, a causeway over a marsh pool (review 3.5-14:
/// neither ever composed).
const WAY_FILL_FT: u8 = 2;

/// Composes one layer onto `layout`/`rules`, updating `owners`. Returns
/// the number of squares the layer claimed.
///
/// The water a claim may not dry is judged against the shallower of the
/// layout's and the `refined` terrain's: water a lower layer laid itself (a
/// ford's wading depth over a marsh pool) is not the terrain's, so a town
/// building that outranks the ford still stands on the made ground beneath
/// it (review 3.5-3).
///
/// # Errors
/// [`BlocksError::Overlay`] when a layer's size differs from the base.
pub fn compose_over(
    layout: &mut TacticalLayout,
    rules: &mut RulesSidecar,
    owners: &mut [Owner],
    layer: &OverlayLayer,
    owner: Owner,
    refined: Option<&TacticalLayout>,
) -> Result<usize, BlocksError> {
    let (w, h) = (layout.width, layout.height);
    let n = w as usize * h as usize;
    let fits = layer.layout.width == w
        && layer.layout.height == h
        && layer.layout.squares.len() == n
        && layer.owned.len() == n
        && owners.len() == n
        && refined.is_none_or(|r| r.squares.len() == n);
    if !fits {
        return Err(BlocksError::overlay(
            owner.name(),
            format_args!("layer is not the {w}x{h} window"),
        ));
    }
    layer.rules.check(w, h)?;
    // Positions on the world's 1/64-square lattice, so a placement's
    // anchor square is the same in every window (review 3.5-8).
    snap_positions(layout);
    let claims = Claims {
        claimed: (0..n)
            .map(|i| claims_square(layout, owners[i], (layer, owner), refined, i))
            .collect(),
        width: w,
        height: h,
    };
    lay_squares(layout, rules, owners, (layer, owner), &claims);
    lay_walls(layout, rules, layer, &claims);
    lay_placements(layout, owners, (layer, owner), refined, &claims);
    lay_lights(layout, layer, &claims);
    Ok(claims.claimed.iter().filter(|c| **c).count())
}

impl OverlayLayer {
    /// The precedence at which the layer of `owner` claims square `i`.
    fn rank(&self, owner: Owner, i: usize) -> Owner {
        if self.soft.get(i).copied().unwrap_or(false) {
            owner.soft()
        } else {
            owner
        }
    }
}

/// Whether a layer takes square `i`, now held by `holder`.
fn claims_square(
    layout: &TacticalLayout,
    holder: Owner,
    (layer, owner): (&OverlayLayer, Owner),
    refined: Option<&TacticalLayout>,
    i: usize,
) -> bool {
    let (sq, cell) = (&layer.layout.squares[i], &layer.rules.squares[i]);
    let keeps_water = sq.water_depth_ft > 0 || cell.deck == Some(true);
    let refined_ft = refined.map_or(u8::MAX, |r| r.squares[i].water_depth_ft);
    let base_ft = layout.squares[i].water_depth_ft.min(refined_ft);
    let rank = layer.rank(owner, i);
    // A town plans its own water (harbours, rivers through it): in its built
    // footprint (not its soft crofts) the base's shallow standing fringe (a
    // shore or marsh edge at most `MADE_GROUND_FT` deep) is made ground; a
    // way fills water up to `WAY_FILL_FT`. An entrance stands on whatever
    // ground its cell has: its few squares are made ground at any depth.
    let made_ground = match rank {
        Owner::Site => true,
        Owner::Town => base_ft <= MADE_GROUND_FT,
        Owner::Ways => base_ft <= WAY_FILL_FT,
        _ => false,
    };
    let outranks = holder < rank || (made_ground && holder == Owner::Water);
    layer.owned[i] && outranks && (keeps_water || base_ft == 0 || made_ground)
}

/// The squares of a window one layer claims, row-major.
struct Claims {
    claimed: Vec<bool>,
    width: u32,
    height: u32,
}

impl Claims {
    fn index(&self, x: i64, y: i64) -> Option<usize> {
        let (x, y) = (u32::try_from(x).ok()?, u32::try_from(y).ok()?);
        (x < self.width && y < self.height).then(|| y as usize * self.width as usize + x as usize)
    }

    /// The square a point in squares falls in, clamped into the window.
    fn anchor(&self, px: f32, py: f32) -> usize {
        #[allow(clippy::cast_possible_truncation)]
        let (x, y) = (px.floor() as i64, py.floor() as i64);
        let x = x.clamp(0, i64::from(self.width) - 1);
        let y = y.clamp(0, i64::from(self.height) - 1);
        self.index(x, y).unwrap_or(0)
    }

    /// Whether the layer claims the square under a point.
    fn hold(&self, px: f32, py: f32) -> bool {
        self.claimed[self.anchor(px, py)]
    }

    /// Whether the layer claims a square beside an edge.
    fn touch(&self, axis: EdgeAxis, x: u32, y: u32) -> bool {
        sides(axis, x, y)
            .iter()
            .any(|&(sx, sy)| self.index(sx, sy).is_some_and(|k| self.claimed[k]))
    }

    /// Whether the layer claims every square beside an edge that lies in the
    /// window, and at least one.
    fn cover(&self, axis: EdgeAxis, x: u32, y: u32) -> bool {
        let mut any = false;
        for (sx, sy) in sides(axis, x, y) {
            match self.index(sx, sy) {
                Some(k) if self.claimed[k] => any = true,
                Some(_) => return false,
                None => {}
            }
        }
        any
    }
}

/// The two squares an edge separates, as signed local coordinates.
const fn sides(axis: EdgeAxis, x: u32, y: u32) -> [(i64, i64); 2] {
    let (x, y) = (x as i64, y as i64);
    match axis {
        EdgeAxis::Horizontal => [(x, y), (x, y - 1)],
        EdgeAxis::Vertical => [(x, y), (x - 1, y)],
    }
}

/// Gives the claimed squares the layer's ground, water, height and rules.
fn lay_squares(
    layout: &mut TacticalLayout,
    rules: &mut RulesSidecar,
    owners: &mut [Owner],
    (layer, owner): (&OverlayLayer, Owner),
    claims: &Claims,
) {
    for (i, _) in claims.claimed.iter().enumerate().filter(|(_, c)| **c) {
        let (base, up) = (&mut layout.squares[i], &layer.layout.squares[i]);
        let deck = layer.rules.squares[i].deck == Some(true);
        base.ground.clone_from(&up.ground);
        if up.water_depth_ft > 0 || !deck {
            base.water_depth_ft = up.water_depth_ft;
        }
        if layer.elevation.get(i).copied().unwrap_or(false) {
            base.elevation_ft = up.elevation_ft;
        }
        owners[i] = layer.rank(owner, i);
        // A claim that keeps the natural ground (a verge) merges onto the
        // natural cell, so the canopy overhead and the rough ground stay;
        // any other claim replaces it (the rules contract, logic/12
        // §scene-sidecar).
        let cell = &mut rules.squares[i];
        if owners[i].keeps_natural() {
            // Cover belongs to what stands on the square; the verge's
            // kept trees bring theirs back from the catalogue.
            cell.cover = None;
        } else {
            *cell = RulesCell::default();
        }
        cell.merge_from(&layer.rules.squares[i]);
        // The rules state the water the layout keeps (under a deck, the
        // base's; review 3.5-14).
        if cell.water_depth_ft.is_some() {
            cell.water_depth_ft = Some(base.water_depth_ft);
        }
    }
}

/// Stands the layer's walls on the edges its claims touch.
///
/// An edge whose every in-window side the layer now owns is the layer's
/// alone: a lower layer's wall there (a farmstead's fence under a town
/// croft, say) would cross the new owner's buildings and yards, so it goes,
/// and only the layer's own walls stand on such edges.
fn lay_walls(
    layout: &mut TacticalLayout,
    rules: &mut RulesSidecar,
    layer: &OverlayLayer,
    claims: &Claims,
) {
    layout.walls.retain(|b| !claims.cover(b.axis, b.x, b.y));
    rules.edges.retain(|b| !claims.cover(b.axis, b.x, b.y));
    for wall in &layer.layout.walls {
        if claims.touch(wall.axis, wall.x, wall.y) {
            layout
                .walls
                .retain(|b| (b.x, b.y, b.axis) != (wall.x, wall.y, wall.axis));
            layout.walls.push(wall.clone());
        }
    }
    for e in &layer.rules.edges {
        if claims.touch(e.axis, e.x, e.y) {
            rules
                .edges
                .retain(|b| (b.x, b.y, b.axis) != (e.x, e.y, e.axis));
            rules.edges.push(e.clone());
        }
    }
}

/// Clears the claimed squares and sets the layer's placements on them.
fn lay_placements(
    layout: &mut TacticalLayout,
    owners: &[Owner],
    (layer, owner): (&OverlayLayer, Owner),
    refined: Option<&TacticalLayout>,
    claims: &Claims,
) {
    layout.placements.retain(|p| !claims.hold(p.x, p.y));
    let [ox, oy] = layout.origin.unwrap_or([0, 0]);
    let snapped = |p: &Placement| Placement {
        x: snap(ox, p.x),
        y: snap(oy, p.y),
        ..p.clone()
    };
    // The ways' own dressing (not the refined scatter the layer started
    // from) also stands beside their claims, on ground no overlay owns: a
    // ford's marker posts in the shallows, reeds on a bank, a milestone
    // past the verge (review 3.5-11; they were dropped for want of a
    // claimed anchor). Fields and towns lay nothing outside their claims.
    let mut inherited: BTreeMap<String, usize> = BTreeMap::new();
    for p in refined.iter().flat_map(|r| &r.placements) {
        *inherited.entry(format!("{:?}", snapped(p))).or_default() += 1;
    }
    let mut own = |p: &Placement| match inherited.get_mut(&format!("{p:?}")) {
        Some(n) if *n > 0 => {
            *n -= 1;
            false
        }
        _ => true,
    };
    let bare = |i: usize| {
        owner == Owner::Ways && matches!(owners[i], Owner::Natural | Owner::Shore | Owner::Water)
    };
    // A town's boats lie moored on the water beside its docks, which no
    // layer claims (review 2026-10-15, gallery 10).
    let afloat = |i: usize, p: &Placement| {
        owner == Owner::Town && owners[i] == Owner::Water && vessel(&p.asset)
    };
    let added = layer.layout.placements.iter().map(snapped).filter(|p| {
        let i = claims.anchor(p.x, p.y);
        let mine = own(p);
        claims.claimed[i] || (mine && bare(i)) || afloat(i, p)
    });
    layout.placements.extend(added);
}

/// Replaces the claimed squares' lights with the layer's.
fn lay_lights(layout: &mut TacticalLayout, layer: &OverlayLayer, claims: &Claims) {
    let [ox, oy] = layout.origin.unwrap_or([0, 0]);
    layout.lights.retain(|l| !claims.hold(l.x, l.y));
    let added = layer.layout.lights.iter().map(|l| {
        let mut l = *l;
        (l.x, l.y) = (snap(ox, l.x), snap(oy, l.y));
        l
    });
    layout
        .lights
        .extend(added.filter(|l| claims.hold(l.x, l.y)));
}

/// Whether an asset is a boat (it floats where it is placed).
fn vessel(asset: &AssetRef) -> bool {
    let AssetRef::Id(id) = asset else {
        return false;
    };
    matches!(
        id.split(".alt").next().unwrap_or(id),
        "prop.rowboat" | "prop.sailboat" | "prop.canoe" | "prop.barge" | "prop.ferry_boat"
    )
}
