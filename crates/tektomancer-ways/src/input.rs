//! Input records: roads and crossings as `tektomancer-settle` writes them to
//! `society/roads.json`, river channels, and the terrain callback.
//!
//! [`Road`] and [`Crossing`] are `tektomancer-settle`'s records field for field, so
//! its JSON deserialises straight into them (fields this crate does not use
//! are ignored); the enums are the shared ones of `tektomancer-ids`.

use serde::{Deserialize, Serialize};

pub use tektomancer_ids::{CrossingKind, RoadClass};

/// Side of one 5-ft square in world metres: a 100 m cell is a 64 × 64
/// block (goal 42), so a square is exactly 1.5625 m. The value is a binary
/// fraction, so square-centre positions are exact in floating point and
/// two windows compute bit-identical positions for a shared square.
pub const SQUARE_M: f64 = 100.0 / 64.0;

/// Per-class 5-ft geometry, from the "Roads" and "Inside a cell" rules of
/// `docs/capstone/mockup-artifact.md` and goal 37.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClassSpec {
    /// Travelled-surface width in squares.
    pub width_sq: u32,
    /// Verge width each side, in squares.
    pub verge_sq: f64,
    /// Whether the class has side ditches beyond the verge.
    pub ditches: bool,
    /// Steepest sustained grade (rise over run) before switchbacks.
    pub max_grade: f64,
    /// Deck width of a bridge on this class, in squares.
    pub deck_sq: u32,
}

/// The ways layer's rules for the shared road classes.
pub trait ClassRules {
    /// Width, verge, ditch, grade and deck rules for the class. `wealth`
    /// does not change geometry, only surface.
    fn spec(self, wealth: u8) -> ClassSpec;
}

impl ClassRules for RoadClass {
    fn spec(self, _wealth: u8) -> ClassSpec {
        let (verge_sq, ditches, deck_sq) = match self {
            Self::Highway => (1.0, true, 4),
            Self::Road => (1.0, false, 3),
            Self::Track => (0.5, false, 2),
            Self::Footpath | Self::None => (0.0, false, 2),
        };
        ClassSpec {
            width_sq: u32::from(self.width_squares()).max(1),
            verge_sq,
            ditches,
            max_grade: f64::from(self.max_grade_pct()) / 100.0,
            deck_sq,
        }
    }
}

fn default_wealth() -> u8 {
    128
}

/// One road object (`tektomancer-settle` `Road`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Road {
    /// 1-based id in build order (u64, as `tektomancer-settle` writes it).
    #[serde(with = "tektomancer_ids::u64_str")]
    pub id: u64,
    /// Class.
    pub class: RoadClass,
    /// Stretches as polylines of `[x_m, y_m]` world metres (x east, y south).
    pub segments: Vec<Vec<[i64; 2]>>,
    /// Wealth of the land the road serves, 0–255 (not in `roads.json`; the
    /// caller fills it from the settlements, default 128). Sets the surface.
    #[serde(default = "default_wealth")]
    pub wealth: u8,
}

/// One crossing object (`tektomancer-settle` `Crossing`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crossing {
    /// 1-based id (u64, as `tektomancer-settle` writes it).
    #[serde(with = "tektomancer_ids::u64_str")]
    pub id: u64,
    /// Bridge, ford or ferry.
    pub kind: CrossingKind,
    /// What is crossed: `river`, `sea` or `lake`.
    #[serde(default)]
    pub water: String,
    /// Position, metres east.
    pub x_m: i64,
    /// Position, metres south.
    pub y_m: i64,
    /// Channel width in metres (0 for open water).
    pub width_m: u32,
    /// Strahler order (0 for open water).
    #[serde(default)]
    pub order: u8,
    /// Highest road class using the crossing.
    pub road_class: RoadClass,
    /// Name of the river.
    #[serde(default)]
    pub river: String,
}

/// A river channel at 5-ft resolution: centreline, bank-to-bank width and
/// thalweg depth. Squares whose centres lie within `width_m / 2` of the
/// (smoothed) centreline are water.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RiverChannel {
    /// Stable id.
    pub id: u64,
    /// Centreline in world metres, upstream first.
    pub centreline: Vec<[f64; 2]>,
    /// Bank-to-bank width, metres.
    pub width_m: f64,
    /// Depth at the centreline, metres.
    pub depth_m: f64,
}

/// The terrain callback: ground height and slope at world positions, and
/// the river channels the window may meet. Implementations must be pure
/// functions of the position, so that neighbouring windows agree.
pub trait Terrain {
    /// Ground height in metres at `(x_m, y_m)`.
    fn height_m(&self, x_m: f64, y_m: f64) -> f64;

    /// Slope as rise over run; defaults to a central difference of
    /// [`Terrain::height_m`] over one square.
    fn slope(&self, x_m: f64, y_m: f64) -> f64 {
        let d = SQUARE_M;
        let gx = (self.height_m(x_m + d, y_m) - self.height_m(x_m - d, y_m)) / (2.0 * d);
        let gy = (self.height_m(x_m, y_m + d) - self.height_m(x_m, y_m - d)) / (2.0 * d);
        tektomancer_ids::pmath::hypot(gx, gy)
    }

    /// River channels near the window; none by default.
    fn channels(&self) -> &[RiverChannel] {
        &[]
    }

    /// Whether the caller rasterises river water itself
    /// ([`Terrain::river_water`]). Then its channels only guide crossings
    /// (flow direction, width, depth) and paint no water, and every place a
    /// way runs over that water becomes a bridge or ford (`plan::wet`).
    fn rivers_rasterised(&self) -> bool {
        false
    }

    /// Whether global square `(gx, gy)` is river water in the caller's
    /// raster; only asked when [`Terrain::rivers_rasterised`].
    fn river_water(&self, gx: i64, gy: i64) -> bool {
        let _ = (gx, gy);
        false
    }

    /// Whether global square `(gx, gy)` is open water (a lake or the sea),
    /// when the caller knows it everywhere (the refined terrain): a ferry
    /// over open water then spans all of it, shore to shore, the same in
    /// every window (review 3.5-9). `None` by default: open-water ferries
    /// span the record's synthetic channel.
    fn open_water(&self, gx: i64, gy: i64) -> Option<bool> {
        let _ = (gx, gy);
        None
    }

    /// The play elevation the map draws at global square `(gx, gy)`, in
    /// feet, when the caller knows it (the refined terrain): a bridge deck
    /// is set from it, so the deck meets the banks the map shows (review
    /// 3.6-6). `None` by default: decks follow [`Terrain::height_m`].
    fn play_ft(&self, gx: i64, gy: i64) -> Option<i16> {
        let _ = (gx, gy);
        None
    }

    /// Whether the ground at global square `(gx, gy)` is wet enough for
    /// water to stand in a ditch (a marsh or low floodplain cell). Dry by
    /// default: ditches then hold no pools.
    fn wet_ground(&self, gx: i64, gy: i64) -> bool {
        let _ = (gx, gy);
        false
    }
}

/// A [`Terrain`] from a height closure plus a channel list.
pub struct FnTerrain<F: Fn(f64, f64) -> f64> {
    /// Height in metres at a world position.
    pub height: F,
    /// River channels.
    pub channels: Vec<RiverChannel>,
}

impl<F: Fn(f64, f64) -> f64> Terrain for FnTerrain<F> {
    fn height_m(&self, x_m: f64, y_m: f64) -> f64 {
        (self.height)(x_m, y_m)
    }

    fn channels(&self) -> &[RiverChannel] {
        &self.channels
    }
}

/// Rounds feet to the canonical 5-ft elevation steps (vocabulary I20).
#[must_use]
pub fn step5(ft: i16) -> i16 {
    let r = (i32::from(ft) + 2).div_euclid(5) * 5;
    i16::try_from(r).unwrap_or(if ft < 0 { i16::MIN + 3 } else { i16::MAX - 2 })
}

/// Water this deep or deeper is swimming; shallower is wading and
/// difficult terrain (vocabulary I15).
pub const SWIM_FT: u8 = 5;

/// Metres to whole feet, rounded (internal resolution before [`step5`]).
#[must_use]
#[allow(clippy::cast_possible_truncation)] // clamped to the i16 range first
pub fn m_to_ft(m: f64) -> i16 {
    (m / 0.3048)
        .round()
        .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16
}
