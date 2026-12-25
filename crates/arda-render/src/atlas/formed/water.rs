//! Water colours of the formed look: sea, lake and saline depth ramps, the
//! stored shore tints and dry salt pans.

use super::{mix, relief_term, rgb, soft_q12, v5, ONE};
use crate::interpolate::smooth;

/// Colour at `depth_mm` (negative reads as zero) on depth stops in
/// millimetres, the last stop holding below it.
pub(super) fn ramp(stops: &[(i64, u32)], depth_mm: i64) -> [i64; 3] {
    let d = depth_mm.max(0);
    for pair in stops.windows(2) {
        let (d0, c0) = pair[0];
        let (d1, c1) = pair[1];
        if d < d1 {
            return mix(rgb(c0), rgb(c1), (d - d0) * ONE / (d1 - d0));
        }
    }
    rgb(stops[stops.len() - 1].1)
}

/// Channels saturated to bytes.
pub(super) fn bytes(c: [i64; 3]) -> [u8; 3] {
    c.map(|v| u8::try_from(v.clamp(0, 255)).unwrap_or(255))
}

/// Sea colour stops by depth (mm): a narrow bright coastal band, teal
/// shelf, blue slope and navy abyss (goal 30).
const SEA_STOPS: [(i64, u32); 8] = [
    (0, 0x7c_c6c4),
    (3_000, 0x44_a0b0),
    (15_000, 0x2a_7f9f),
    (60_000, 0x1d_6388),
    (200_000, 0x14_4b72),
    (1_500_000, 0x0d_3a60),
    (4_000_000, 0x0a_3055),
    (6_000_000, 0x08_2849),
];

/// Seafloor colour for one fine point: depth ramp with gentle broad relief
/// so shelf edges and submarine valleys read (logic/04 §atlas-formed sea).
pub(in crate::atlas) fn sea(depth_mm: i64, broad: (i64, i64)) -> [u8; 3] {
    let c = ramp(&SEA_STOPS, depth_mm);
    let l = soft_q12(relief_term(broad.0, broad.1, 2_560) * 2);
    let k = ONE + 614 * l / ONE;
    bytes(std::array::from_fn(|ch| c[ch] * k / ONE))
}

/// Stored shore classes on water: tidal flats read as wet sand-grey
/// shallows, estuaries as sediment-laden green-teal water.
pub(in crate::atlas) fn shore_water(c: [u8; 3], depth_mm: i64, w: &[i64; 8]) -> [u8; 3] {
    let base = c.map(i64::from);
    let total: i64 = w[1..].iter().sum::<i64>().max(1);
    let shallow = ONE - smooth(500, 4_000, depth_mm);
    let flat = mix(base, rgb(0xa6_a283), w[6] * ONE / total * shallow / ONE);
    bytes(mix(flat, rgb(0x4f_8c86), w[7] * ONE / total * 2 / 3))
}

/// Saline lake water by depth (mm): lighter turquoise than fresh lakes,
/// over pale evaporite shallows (goal 12, recipe 7).
const SALINE_STOPS: [(i64, u32); 5] = [
    (0, 0xa8_e2d6),
    (1_500, 0x78_cfc6),
    (5_000, 0x4f_b3b4),
    (15_000, 0x35_93a2),
    (40_000, 0x26_7890),
];

/// Saline lake colour for one fine point below the saved water surface.
pub(in crate::atlas) fn saline_lake(depth_mm: i64) -> [u8; 3] {
    bytes(ramp(&SALINE_STOPS, depth_mm))
}

/// A dry salt pan over land colour `c`: white evaporite crust (Q12 weight
/// `crust`) and pale clay mudflats (`mudflat`) keep a little of the land's
/// light and shade (goal 12, recipe 7).
pub(in crate::atlas) fn pan(c: [u8; 3], crust: i64, mudflat: i64) -> [u8; 3] {
    let base = c.map(i64::from);
    let out = mix(base, rgb(0xd9_cdb0), mudflat * 13 / 16);
    bytes(mix(out, rgb(0xf0_ece2), crust * 7 / 8))
}

/// Lake water by depth (mm): a lighter shallow margin grading to deep blue
/// (goal 29).
const LAKE_STOPS: [(i64, u32); 6] = [
    (0, 0x74_b8c8),
    (1_500, 0x4a_9cc0),
    (5_000, 0x2d_78ab),
    (15_000, 0x1c_5690),
    (40_000, 0x14_4174),
    (120_000, 0x0f_3462),
];

/// Lake colour for one fine point below the saved water surface; `v6`
/// false keeps the recipe-5 stops ([`v5::lake`]).
pub(in crate::atlas) fn lake(depth_mm: i64, v6: bool) -> [u8; 3] {
    if !v6 {
        return v5::lake(depth_mm);
    }
    bytes(ramp(&LAKE_STOPS, depth_mm))
}
