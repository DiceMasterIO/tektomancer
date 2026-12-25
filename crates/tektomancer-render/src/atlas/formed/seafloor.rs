//! Recipe-9 sea colour (logic/04 §atlas-formed sea): the depth ramp over a
//! smoothed depth, and seafloor relief that fades out with depth.
//!
//! The saved seabed carries carved submarine channels and flat-floored pits
//! a few hundred metres wide. Drawn raw they show twice: the 1 km relief
//! gradients alias the narrow channels into arcs and ripples across the open
//! sea, and the ramp turns a 60 m pit in a 20 m shelf into a dark round blob
//! with stair-stepped walls. Here the ramp reads a smoothed depth beyond the
//! coastal band, so the waterline keeps its bright edge, and relief light fades
//! to nothing in deep water, where a few metres of channel carry no colour.

use super::water::{bytes, sea};
use super::{mix, relief_term, rgb, shore_share, soft_q12};
use crate::interpolate::{smooth, ONE};

/// Depth (mm) where the smoothed depth starts to replace the raw one.
const SMOOTH_FROM_MM: i64 = 300;
/// Depth (mm) where it fully has.
const SMOOTH_FULL_MM: i64 = 3_000;
/// Depth (mm) beyond which smoothing is not needed (ramp stops are far apart).
const SMOOTH_DEEP_MM: i64 = 150_000;
/// Depth (mm) up to which seafloor relief light is at full strength.
const RELIEF_FULL_MM: i64 = 25_000;
/// Depth (mm) from which there is none.
const RELIEF_NONE_MM: i64 = 130_000;

/// Q12 weight of the smoothed depth in the ramp at raw `depth_mm`.
pub(in crate::atlas) fn smoothing_weight(depth_mm: i64) -> i64 {
    smooth(SMOOTH_FROM_MM, SMOOTH_FULL_MM, depth_mm)
        * (ONE - smooth(SMOOTH_DEEP_MM / 2, SMOOTH_DEEP_MM, depth_mm))
        / ONE
}

/// Whether the smoothed depth can matter at this raw depth, so callers
/// skip taking it elsewhere.
pub(in crate::atlas) fn wants_smoothing(depth_mm: i64) -> bool {
    depth_mm > SMOOTH_FROM_MM && depth_mm < SMOOTH_DEEP_MM
}

/// Q12 strength of seafloor relief light at `depth_mm`.
pub(in crate::atlas) fn relief_weight(depth_mm: i64) -> i64 {
    ONE - smooth(RELIEF_FULL_MM, RELIEF_NONE_MM, depth_mm)
}

/// Whether relief light has any strength at this depth.
pub(in crate::atlas) fn wants_relief(depth_mm: i64) -> bool {
    depth_mm < RELIEF_NONE_MM
}

/// Seafloor colour: the ramp at a depth blended from the raw toward
/// `smoothed_mm` away from the coast, lit by the broad gradients `broad`
/// at the strength the depth allows.
pub(in crate::atlas) fn sea_soft(depth_mm: i64, smoothed_mm: i64, broad: (i64, i64)) -> [u8; 3] {
    let raw = depth_mm.max(0);
    let w = smoothing_weight(raw);
    let depth = raw + (smoothed_mm.max(0) - raw) * w / ONE;
    let flat = sea(depth, (0, 0));
    let weight = relief_weight(raw);
    if weight == 0 {
        return flat;
    }
    let l = soft_q12(relief_term(broad.0, broad.1, 2_560) * 2);
    let k = ONE + 614 * l / ONE * weight / ONE;
    bytes(std::array::from_fn(|ch| i64::from(flat[ch]) * k / ONE))
}

/// Stored shore classes on water, feathered: tidal flats tint water
/// shallower than 0.5-4 m toward wet sand-grey, estuaries two-thirds toward
/// turbid teal. The class share is the plain bilinear weight, so the tint
/// ramps over a cell instead of stepping where the 100 m grid does.
pub(in crate::atlas) fn shore_water_soft(c: [u8; 3], depth_mm: i64, w: &[i64; 8]) -> [u8; 3] {
    let base = c.map(i64::from);
    let shallow = ONE - smooth(500, 4_000, depth_mm);
    let flat = mix(base, rgb(0xa6_a283), shore_share(w[6]) * shallow / ONE);
    bytes(mix(flat, rgb(0x4f_8c86), shore_share(w[7]) * 2 / 3))
}
