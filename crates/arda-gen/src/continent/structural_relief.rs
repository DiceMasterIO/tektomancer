//! Globally addressable integer structural relief.
//!
//! The logic/02 structural-relief rule adds kilometre-scale relief to the
//! initial 100 m bed using absolute coordinates and nearby coarse relief.
//! The two integer-noise lattices have 8 km and 4 km spacing; the maximum
//! ungated height change is 1,081,344 mm.
use crate::noise::value_noise;

/// Cells 5 km around one, on the 100 m lattice.
pub(crate) const OFFSETS: [(i32, i32); 8] = [
    (0, 50),
    (0, -50),
    (50, 0),
    (-50, 0),
    (35, 35),
    (35, -35),
    (-35, 35),
    (-35, -35),
];
const SEED_BROAD: u64 = 0x5354_5255_4354_3234;
const SEED_DETAIL: u64 = 0x5354_5255_4354_3132;

/// The ungated structural elevation delta at an absolute 100 m cell, in mm.
#[must_use]
pub(crate) fn raw_delta_mm(seed: u64, abs_x: i32, abs_y: i32) -> i64 {
    let broad = i64::from(value_noise(seed ^ SEED_BROAD, abs_x, abs_y, 80));
    let detail = i64::from(value_noise(seed ^ SEED_DETAIL, abs_x, abs_y, 40));
    23 * broad + 10 * detail
}

/// Height range of the coarse surface at an absolute cell and 5 km around it,
/// in mm.
#[must_use]
pub(crate) fn coarse_range_mm(
    abs_x: i32,
    abs_y: i32,
    coarse_here: i32,
    mut coarse_at: impl FnMut(i32, i32) -> i32,
) -> i64 {
    let mut lo = i64::from(coarse_here);
    let mut hi = lo;
    for (dx, dy) in OFFSETS {
        let v = i64::from(coarse_at(
            abs_x.saturating_add(dx),
            abs_y.saturating_add(dy),
        ));
        lo = lo.min(v);
        hi = hi.max(v);
    }
    hi - lo
}

/// Window-independent gate from the absolute-coordinate nearby coarse range, Q16.
#[must_use]
pub(crate) fn relief_gate_q16(
    abs_x: i32,
    abs_y: i32,
    coarse_here: i32,
    coarse_at: impl FnMut(i32, i32) -> i32,
) -> i64 {
    // Exactly the saved local-relief gate: (range_m - 400) / 1600.
    let range = coarse_range_mm(abs_x, abs_y, coarse_here, coarse_at);
    ((range - 400_000) * 65_536 / 1_600_000).clamp(0, 65_536)
}

/// Structural height at an absolute cell, based only on global inputs.
///
/// Ocean and nonpositive regional cells retain their original height. Land may
/// cross below sea level without a shoreline clamp; the shared physical water
/// pass classifies the resulting bed.
#[must_use]
pub(crate) fn sample_height(
    seed: u64,
    abs_x: i32,
    abs_y: i32,
    initial_mm: i32,
    coarse_mm: i32,
    coarse_at: impl FnMut(i32, i32) -> i32,
) -> i32 {
    if initial_mm <= 0 || coarse_mm <= 0 {
        return initial_mm;
    }
    let gate = relief_gate_q16(abs_x, abs_y, coarse_mm, coarse_at);
    let delta = raw_delta_mm(seed, abs_x, abs_y) * gate / 65_536;
    #[allow(clippy::cast_possible_truncation)] // The sum is explicitly clamped to i32.
    let bounded =
        (i64::from(initial_mm) + delta).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    bounded
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: (i32, i32) = (2432, 1920);

    /// Regional heights of 1 km but for one neighbour 5 km east.
    fn one_neighbour(height: i32) -> impl Fn(i32, i32) -> i32 {
        move |x, y| {
            if (x, y) == (AT.0 + 50, AT.1) {
                height
            } else {
                1_000_000
            }
        }
    }

    #[test]
    fn structural_relief_is_gated_by_the_regional_range() {
        let raw = raw_delta_mm(42, AT.0, AT.1);
        assert!(raw < -100_000);
        // (neighbour height, gate, share of the raw delta applied)
        for (height, gate, delta) in [
            (1_400_000, 0, 0),
            (1_800_000, 16_384, raw / 4),
            (3_000_000, 65_536, raw),
        ] {
            let near = one_neighbour(height);
            assert_eq!(relief_gate_q16(AT.0, AT.1, 1_000_000, &near), gate);
            let h = sample_height(42, AT.0, AT.1, 100_000, 1_000_000, &near);
            assert_eq!(i64::from(h), 100_000 + delta, "{height}");
        }
        // Sea stays untouched, whether the sample or the region is sea.
        for (initial, coarse) in [(-100_000, 1_000_000), (0, 1_000_000), (100_000, 0)] {
            let h = sample_height(42, AT.0, AT.1, initial, coarse, one_neighbour(3_000_000));
            assert_eq!(h, initial);
        }
    }

    #[test]
    fn integer_extremes_stay_within_the_delta_bound() {
        for (x, y) in [(0, 0), (-1, -1), (i32::MAX, i32::MIN), (i32::MIN, i32::MAX)] {
            assert!(raw_delta_mm(42, x, y).abs() <= 1_081_344);
            let max = sample_height(42, x, y, i32::MAX, i32::MAX, |_, _| i32::MIN);
            assert!(max >= i32::MAX - 1_081_344);
            let min = sample_height(42, x, y, i32::MIN, i32::MIN, |_, _| i32::MAX);
            assert_eq!(min, i32::MIN);
        }
    }
}
