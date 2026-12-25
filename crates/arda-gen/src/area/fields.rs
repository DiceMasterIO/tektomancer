//! Per-cell quantities derived from relief and drainage (artifact, Water).
//!
//! "Two derived quantities matter more than the rivers themselves for what
//! follows": height above the nearest downstream watercourse, which decides
//! floodplain, and a wetness index combining how much land drains through a
//! cell with how flat it is.
//!
//! Nothing here calls `ln`, `tan`, or `atan2`. Architecture §Q4 bars libm
//! variance from sim paths, and a float here would agree with itself on one
//! platform while breaking the cross-platform golden gate.

use super::N;
use crate::continent::erode::NEIGHBOURS;

/// Floodplain band, from height above the nearest watercourse.
///
/// The artifact's bands: "under about a metre it is marsh, under two and a
/// half it floods, and the terrace two to fifteen metres up is dry, close to
/// water and flat".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Floodplain {
    /// Under 1 m above the watercourse.
    Marsh,
    /// 1 m to 2.5 m — floods.
    Floods,
    /// 2 m to 15 m — the dry terrace settlements stand on.
    Terrace,
    /// Above the terrace, or with no watercourse below it.
    Dry,
}

/// Millimetres above the watercourse at each band edge.
const MARSH_MM: u32 = 1_000;

/// Flow the watercourse must carry, in thousandth-cumecs, before the flat
/// ground beside it is marsh rather than meadow.
///
/// `MARSH_MM` alone puts a wetland belt around every rill. A floodplain
/// marsh is ground a river floods laterally, and the width of that belt
/// scales with the river; a channel carrying a few litres a second has no
/// floodplain at all. Measured on seed 436342 before this gate, marsh
/// covered 9.47% of land (22,415 km²) against the 2-6% real temperate
/// landscapes carry, and the median marsh cell sat beside a channel
/// moving 0.114 m³/s — a ditch. Sampling 20,000 marsh cells by the
/// discharge of their nearest channel: a floor of 0.05 m³/s leaves 7.7%
/// of land marsh, 0.2 leaves 3.4%, 1.0 leaves 1.4%. 0.2 m³/s lands
/// inside the real band.
pub const MARSH_MIN_DISCHARGE_MILLI: u64 = 200;
const FLOODS_MM: u32 = 2_500;
const TERRACE_MM: u32 = 15_000;

/// Classifies a cell from its height above the nearest watercourse.
#[must_use]
pub const fn floodplain(hand_mm: u32) -> Floodplain {
    if hand_mm < MARSH_MM {
        Floodplain::Marsh
    } else if hand_mm < FLOODS_MM {
        Floodplain::Floods
    } else if hand_mm <= TERRACE_MM {
        Floodplain::Terrace
    } else {
        Floodplain::Dry
    }
}

/// Topographic wetness index, 0-255.
///
/// The artifact's description is "how much land drains through a cell with
/// how flat it is" — the standard `ln(A / tan β)`, evaluated here as an
/// integer log2 of drainage area over a fixed-point slope, so no libm call
/// is involved.
#[must_use]
pub fn wetness(drainage: u32, slope_milli_deg: u16) -> u8 {
    // log2(A) in 0..=18 for a 512x512 tile, scaled to give headroom.
    let log_a = i64::from(drainage.max(1).ilog2()) * 16;
    // Flatter ground is wetter. Guard the flat case rather than dividing by
    // zero; one milli-degree is the smallest slope we represent.
    let slope = i64::from(slope_milli_deg.max(1));
    let twi = log_a * 1000 / slope.max(1);
    u8::try_from(twi.clamp(0, 255)).unwrap_or(255)
}

/// Slope in thousandths of a degree and downslope bearing in degrees.
///
/// Uses the steepest of the eight neighbours. `slope_milli_deg` saturates at
/// 65.535 degrees, so cliffs past that clamp — steeper ground than the
/// artifact's 35-degree repose angle should not survive erosion anyway.
#[must_use]
#[allow(clippy::cast_sign_loss)] // callers bounds-check 0 <= x,y < N
pub fn slope_and_aspect(heights: &[i32], x: i32, y: i32) -> (u16, u16) {
    let here = heights[(y * N + x) as usize];
    let mut best: Option<(i64, i32, i32)> = None;

    for (dx, dy) in NEIGHBOURS {
        let (nx, ny) = (x + dx, y + dy);
        if nx < 0 || ny < 0 || nx >= N || ny >= N {
            continue;
        }
        let drop = i64::from(here) - i64::from(heights[usize::try_from(ny * N + nx).unwrap_or(0)]);
        if drop <= 0 {
            continue;
        }
        let run = if dx != 0 && dy != 0 { 141_421 } else { 100_000 };
        // Gradient scaled by 10_000 so the comparison stays integral.
        let grad = drop * 10_000 / run;
        if best.is_none_or(|(bg, _, _)| grad > bg) {
            best = Some((grad, dx, dy));
        }
    }

    let Some((grad, dx, dy)) = best else {
        return (0, 0);
    };
    (atan_milli_deg(grad), bearing_deg(dx, dy))
}

/// `atan` of a gradient scaled by 10_000, returned in thousandths of a
/// degree. A 16-entry table with linear interpolation between entries; no
/// libm, and identical on every platform.
pub(crate) fn atan_milli_deg(grad_10k: i64) -> u16 {
    // atan(i/8) in milli-degrees, for i = 0..=16 (gradient 0 to 2.0).
    const TABLE: [i64; 17] = [
        0, 7_125, 14_036, 20_556, 26_565, 32_005, 36_870, 41_186, 45_000, 48_366, 51_340, 53_973,
        56_310, 58_392, 60_255, 61_928, 63_435,
    ];
    let step: i64 = 10_000 / 8; // gradient units per table entry
    let slot = (grad_10k / step).clamp(0, 16);
    let i = usize::try_from(slot).unwrap_or(0);
    if i >= 16 {
        return u16::try_from(TABLE[16].min(65_535)).unwrap_or(u16::MAX);
    }
    let frac = grad_10k - slot * step;
    let v = TABLE[i] + (TABLE[i + 1] - TABLE[i]) * frac / step;
    u16::try_from(v.clamp(0, 65_535)).unwrap_or(u16::MAX)
}

/// Compass bearing of a neighbour offset, degrees clockwise from north.
const fn bearing_deg(dx: i32, dy: i32) -> u16 {
    match (dx, dy) {
        (0, -1) => 0,
        (1, -1) => 45,
        (1, 0) => 90,
        (1, 1) => 135,
        (0, 1) => 180,
        (-1, 1) => 225,
        (-1, 0) => 270,
        (-1, -1) => 315,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sixteen for each doubling of the drained cells, over the slope in degrees.
    #[test]
    fn wetness_grows_with_drainage_on_gentle_ground() {
        for (drainage, slope, expected) in [
            (1_024, 1_000, 160),
            (10, 500, 96),
            (1 << 16, 1_000, 255),
            (0, 0, 0),
            (2, 0, 255),
        ] {
            assert_eq!(wetness(drainage, slope), expected, "{drainage} {slope}");
        }
    }
}
