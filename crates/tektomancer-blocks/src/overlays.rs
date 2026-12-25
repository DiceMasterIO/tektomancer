//! The overlay seam: ways, fields and town layers composed onto the refined
//! terrain by reservation precedence (logic/09 §reservations).
//!
//! Each layer is a full-size `TacticalLayout` of the same window plus its
//! `RulesSidecar` format 2 and an `owned` mask of the squares it reserves.
//! [`compose_over`] lets a layer claim an owned square only when the square's
//! current owner has lower precedence, and never lets it turn base water
//! into dry land: a layer over water must keep water or lay a deck (a road
//! over water is a bridge or ford; a building never stands on water,
//! logic/09 §reservations). A claimed square takes the layer's ground,
//! water, rules, placements, lights and walls; its natural scatter and
//! natural rules are dropped (Invariant 7: one owner per square), except
//! that a verge, which keeps the natural ground, merges its rules onto the
//! natural cell ([`Owner::keeps_natural`]).

mod compose;

pub use compose::compose_over;

use crate::BlocksError;
use rayon::prelude::*;
use tektomancer_scene::RulesSidecar;
use tektomancer_tactical::layout::TacticalLayout;
use tektomancer_tactical::Library;

/// Who reserves a square, in rising precedence (logic/09 §reservations:
/// town 1 > ways 2 > water 3 > fields 4 > natural ground). Two soft
/// claims sit between: a road's verge yields to fields, and the open
/// ground of a town's footprint (crofts) yields to water and roads.
/// Cliffs and beaches are the terrain's own ([`Owner::Shore`]): no field
/// or croft takes them, roads and buildings may (review 3.5-13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Owner {
    /// Free natural ground and cliffs, from tektomancer-refine.
    Natural,
    /// A road's verge that kept the natural ground, from tektomancer-ways.
    Verge,
    /// Farmland, pasture, compounds and lanes, from tektomancer-fields.
    Fields,
    /// Paddocks, orchards and gardens of a town's footprint, from tektomancer-town.
    Croft,
    /// Cliffs and beaches, from tektomancer-refine: not open ground to farm.
    Shore,
    /// Rivers, lakes and sea, from tektomancer-refine.
    Water,
    /// Roads, bridges and fords, from tektomancer-ways.
    Ways,
    /// Streets, plots, buildings and walls, from tektomancer-town.
    Town,
    /// A dungeon or cave entrance and the clear ground around it
    /// (logic/18 §site-entrance): above every other claim, so a party can
    /// always stand there.
    Site,
}

impl Owner {
    /// Short name for metadata.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Natural => "natural",
            Self::Verge => "verge",
            Self::Fields => "fields",
            Self::Croft => "croft",
            Self::Shore => "shore",
            Self::Water => "water",
            Self::Ways => "ways",
            Self::Town => "town",
            Self::Site => "site",
        }
    }

    /// The owner of a refined square before any overlay: water, a cliff
    /// or beach ([`Owner::Shore`]), or natural ground.
    #[must_use]
    pub fn of_base(sq: &tektomancer_tactical::layout::Square) -> Self {
        if sq.water_depth_ft > 0 {
            Self::Water
        } else if matches!(sq.ground.as_str(), "cliff" | "sand") {
            Self::Shore
        } else {
            Self::Natural
        }
    }

    /// Whether a claim at this precedence keeps the natural ground and its
    /// trees beneath it (a road's verge), so it merges its rules onto the
    /// natural cell instead of replacing it.
    #[must_use]
    pub const fn keeps_natural(self) -> bool {
        matches!(self, Self::Verge)
    }

    /// The precedence of this layer's soft claims.
    #[must_use]
    pub const fn soft(self) -> Self {
        match self {
            Self::Ways => Self::Verge,
            Self::Town => Self::Croft,
            other => other,
        }
    }
}

/// What an overlay provider sees: the window in world squares, the world
/// seed, the refined base layout and the library the result must resolve
/// against.
#[derive(Debug, Clone, Copy)]
pub struct OverlayCtx<'a> {
    /// First square column (world squares, 64 per cell).
    pub gsx0: i64,
    /// First square row.
    pub gsy0: i64,
    /// Width in squares.
    pub width: u32,
    /// Height in squares.
    pub height: u32,
    /// World seed.
    pub seed: u64,
    /// The refined layout of the window, before any overlay.
    pub base: &'a TacticalLayout,
    /// The asset library; layers degrade missing keys against it.
    pub library: &'a Library,
}

/// One overlay's contribution to a window.
#[derive(Debug, Clone)]
pub struct OverlayLayer {
    /// The layer's layout of the whole window (same size as the base).
    pub layout: TacticalLayout,
    /// Its rules, format 2, same size.
    pub rules: RulesSidecar,
    /// Row-major: the squares it reserves.
    pub owned: Vec<bool>,
    /// Row-major: owned squares claimed only at the layer's soft precedence
    /// ([`Owner::soft`]); empty for none.
    pub soft: Vec<bool>,
    /// Row-major: claimed squares that take the layer's elevation, where
    /// the layer knows the height (a town's levelled floors and squares, a
    /// wall-walk); every other claimed square keeps the refined base's
    /// (the rules contract: a layer states only what it knows). Empty for
    /// none.
    pub elevation: Vec<bool>,
    /// Row-major: squares filled by a relaxed fill and marked for review
    /// (goal 47; the town WFC's `TownBlock::relaxed`); empty for none.
    pub review: Vec<bool>,
}

/// Supplies the ways, fields, town and site layers of a window. Every method
/// must be a pure function of global coordinates and the seed, so that
/// neighbouring windows agree (goal 46). A provider without a layer
/// answers `Ok(None)`.
pub trait Overlays: Send + Sync + std::fmt::Debug {
    /// Roads, bridges and fords (tektomancer-ways).
    ///
    /// # Errors
    /// [`BlocksError::Overlay`].
    fn ways(&self, _ctx: &OverlayCtx<'_>) -> Result<Option<OverlayLayer>, BlocksError> {
        Ok(None)
    }

    /// Fields, compounds and lanes (tektomancer-fields).
    ///
    /// # Errors
    /// [`BlocksError::Overlay`].
    fn fields(&self, _ctx: &OverlayCtx<'_>) -> Result<Option<OverlayLayer>, BlocksError> {
        Ok(None)
    }

    /// Streets, plots and buildings (tektomancer-town).
    ///
    /// # Errors
    /// [`BlocksError::Overlay`].
    fn town(&self, _ctx: &OverlayCtx<'_>) -> Result<Option<OverlayLayer>, BlocksError> {
        Ok(None)
    }

    /// Dungeon and cave entrances (logic/18 §site-entrance).
    ///
    /// # Errors
    /// [`BlocksError::Overlay`].
    fn sites(&self, _ctx: &OverlayCtx<'_>) -> Result<Option<OverlayLayer>, BlocksError> {
        Ok(None)
    }
}

/// One provider method.
type LayerFn = fn(&dyn Overlays, &OverlayCtx<'_>) -> Result<Option<OverlayLayer>, BlocksError>;

/// Applies the providers' layers in the fixed order ways, fields, town,
/// sites.
/// Returns the names of the layers that claimed at least one square.
///
/// # Errors
/// A provider's error, or a layer that does not fit the window.
pub fn compose_all(
    ctx: &OverlayCtx<'_>,
    overlays: &dyn Overlays,
    layout: &mut TacticalLayout,
    rules: &mut RulesSidecar,
    owners: &mut [Owner],
) -> Result<Applied, BlocksError> {
    let mut applied = Vec::new();
    let mut review = Vec::new();
    let steps: [(Owner, LayerFn); 4] = [
        (Owner::Ways, |o, c| o.ways(c)),
        (Owner::Fields, |o, c| o.fields(c)),
        (Owner::Town, |o, c| o.town(c)),
        (Owner::Site, |o, c| o.sites(c)),
    ];
    // Each provider reads only the context, never another's layer, so the
    // four run at once (goal 50) on the shared, bounded rayon pool (review
    // 3.6-12: not a thread each per window); they are composed in the
    // fixed order.
    let layers: Vec<Result<Option<OverlayLayer>, BlocksError>> = steps
        .par_iter()
        .map(|&(_, get)| get(overlays, ctx))
        .collect();
    for ((owner, _), layer) in steps.into_iter().zip(layers) {
        if let Some(layer) = layer? {
            if compose_over(layout, rules, owners, &layer, owner, Some(ctx.base))? > 0 {
                applied.push(owner.name());
            }
            // Review marks count only where the layer kept its claim.
            let kept = |i: usize| {
                owners
                    .get(i)
                    .is_some_and(|&o| o == owner || o == owner.soft())
            };
            review.extend(
                (0..layer.review.len())
                    .filter(|&i| layer.review[i] && kept(i))
                    .filter_map(|i| u32::try_from(i).ok()),
            );
        }
    }
    // Worked ground keeps its headlands (logic/09 §reservations).
    crate::headland::apply(layout, rules, owners);
    rules.edges.sort_by_key(|e| (e.axis, e.y, e.x));
    layout.walls.sort_by_key(|w| (w.axis, w.y, w.x));
    review.sort_unstable();
    review.dedup();
    Ok(Applied {
        layers: applied,
        review,
    })
}

/// What [`compose_all`] applied.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    /// Overlay layers that claimed at least one square, in order.
    pub layers: Vec<&'static str>,
    /// Row-major squares an overlay filled with a relaxed fill (goal 47).
    pub review: Vec<u32>,
}
