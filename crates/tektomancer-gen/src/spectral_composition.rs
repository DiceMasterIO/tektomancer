//! Continuous integer composition of continental macro and signed spectral relief.
//!
//! Callers own the physical sampling of the surrounding macro heights; this
//! module chooses neither a lattice nor a coast mask.

use tektomancer_core::{fixed::round_ratio, HeightMm, TerrainPoint};

use crate::spectral::SpectralError;

/// Full-scale gain for source-composition recipe version 2.
pub const FULL_GAIN_Q32: u64 = 1_u64 << 32;
/// The inherited range where the previous gate first reached full relief.
pub const FULL_RANGE_MM: u32 = 2_000_000;
const KM_UM: i64 = 1_000_000_000;

/// Monotone C1 relief gain with no 400 m activation threshold.
///
/// The quartic preserves the old 800 m quarter-gain anchor and full gain at
/// 2 km. Q32 representation only quantizes physically negligible sub-metre
/// ranges; the final composed height is rounded once to millimetres.
#[must_use]
pub fn smooth_relief_gain_q32(range_mm: u32) -> u64 {
    let r = u128::from(range_mm.min(FULL_RANGE_MM));
    let s = u128::from(FULL_RANGE_MM);
    ratio_q32(
        r * r * (59 * s * s + 74 * r * s - 85 * r * r),
        48 * s * s * s * s,
    )
}

/// `numerator / denominator` as the nearest Q32 gain, at most the full one.
fn ratio_q32(numerator: u128, denominator: u128) -> u64 {
    u64::try_from((numerator * u128::from(FULL_GAIN_Q32) + denominator / 2) / denominator)
        .unwrap_or(FULL_GAIN_Q32)
}

fn smoothstep_q32(distance_um: i64) -> u64 {
    let d = u128::try_from(distance_um.clamp(0, KM_UM)).unwrap_or(0);
    let s = u128::try_from(KM_UM).unwrap_or(1);
    ratio_q32(d * d * (3 * s - 2 * d), s * s * s)
}

fn multiply_q32(a: u64, b: u64) -> u64 {
    u64::try_from(
        (u128::from(a) * u128::from(b) + u128::from(FULL_GAIN_Q32 / 2)) / u128::from(FULL_GAIN_Q32),
    )
    .unwrap_or(FULL_GAIN_Q32)
}

/// C1 spectral taper based solely on the existing two-node forced-ocean rim.
///
/// The macro source is already negative between its forced nodes: x<=1 km
/// at the west and x>=width-2 km at the east, likewise north/south. Relief is
/// zero there, rises over the adjacent 1 km cell, and is unchanged inland.
/// Beyond the nominal right/bottom extent it remains zero.
#[must_use]
pub fn forced_rim_taper_q32(point: TerrainPoint, width_km: u32, height_km: u32) -> u64 {
    let right = (i64::from(width_km) - 2) * KM_UM;
    let bottom = (i64::from(height_km) - 2) * KM_UM;
    [
        smoothstep_q32(point.x_um.saturating_sub(KM_UM)),
        smoothstep_q32(right.saturating_sub(point.x_um)),
        smoothstep_q32(point.y_um.saturating_sub(KM_UM)),
        smoothstep_q32(bottom.saturating_sub(point.y_um)),
    ]
    .into_iter()
    .fold(FULL_GAIN_Q32, multiply_q32)
}

/// Source-composition recipe version 2: local-range gain and forced-rim taper.
///
/// Both factors are applied to signed relief before one final height rounding.
/// The macro surface remains unchanged, including its forced-ocean values.
pub fn compose_smooth_relief(
    macro_height: HeightMm,
    relief: HeightMm,
    range_mm: u32,
    taper_q32: u64,
) -> Result<HeightMm, SpectralError> {
    if taper_q32 > FULL_GAIN_Q32 {
        return Err(SpectralError::InvalidReliefGate);
    }
    let gain = i128::from(smooth_relief_gain_q32(range_mm));
    let product = i128::from(relief.raw()) * gain * i128::from(taper_q32);
    raised(macro_height, product, i128::from(FULL_GAIN_Q32).pow(2))
}

/// `macro_height` plus `numerator / denominator` millimetres, rounded once.
fn raised(
    macro_height: HeightMm,
    numerator: i128,
    denominator: i128,
) -> Result<HeightMm, SpectralError> {
    i32::try_from(i128::from(macro_height.raw()) + round_ratio(numerator, denominator))
        .map(HeightMm::new)
        .map_err(|_| SpectralError::ArithmeticOverflow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relief_gain_rises_smoothly_to_full() {
        let gains = [0, 800_000, FULL_RANGE_MM, u32::MAX].map(smooth_relief_gain_q32);
        assert_eq!(gains, [0, FULL_GAIN_Q32 / 4, FULL_GAIN_Q32, FULL_GAIN_Q32]);
        let all: Vec<_> = (0..=FULL_RANGE_MM)
            .step_by(1_000)
            .map(smooth_relief_gain_q32)
            .collect();
        assert!(all.windows(2).all(|w| w[0] <= w[1]));
        assert!(smooth_relief_gain_q32(100_000) > 0);
    }

    #[test]
    fn composed_relief_is_signed_and_checked() {
        let compose = |base, relief, range, gate| {
            compose_smooth_relief(HeightMm::new(base), HeightMm::new(relief), range, gate)
        };
        for (base, relief) in [(-1_000_000, 700_000), (0, -700_000), (1_000_000, 0)] {
            let got = compose(base, relief, FULL_RANGE_MM, FULL_GAIN_Q32);
            assert_eq!(got, Ok(HeightMm::new(base + relief)));
        }
        let [up, down] =
            [900_000, -900_000].map(|r| compose(0, r, 400_000, FULL_GAIN_Q32).unwrap().raw());
        assert!(up > 0 && up == -down);
        use SpectralError::{ArithmeticOverflow, InvalidReliefGate};
        for (base, relief, gate, want) in [
            (i32::MAX, 1, FULL_GAIN_Q32, ArithmeticOverflow),
            (i32::MIN, -1, FULL_GAIN_Q32, ArithmeticOverflow),
            (0, 1, FULL_GAIN_Q32 + 1, InvalidReliefGate),
        ] {
            assert_eq!(compose(base, relief, FULL_RANGE_MM, gate), Err(want));
        }
    }

    #[test]
    fn the_forced_rim_tapers_to_zero_on_every_side() {
        let taper =
            |x_um: i64, y_um: i64| forced_rim_taper_q32(TerrainPoint { x_um, y_um }, 102, 204);
        let full = FULL_GAIN_Q32;
        // (x, y) in half kilometres.
        for (x, y, want) in [
            (0, 160, 0),
            (2, 160, 0),
            (200, 160, 0),
            (202, 160, 0),
            (206, 160, 0),
            (80, 0, 0),
            (80, 2, 0),
            (80, 404, 0),
            (80, 406, 0),
            (80, 410, 0),
            (0, 0, 0),
            (3, 160, full / 2),
            (199, 160, full / 2),
            (4, 160, full),
            (198, 160, full),
            (80, 4, full),
            (80, 402, full),
        ] {
            assert_eq!(taper(x * KM_UM / 2, y * KM_UM / 2), want, "{x},{y}");
        }
    }
}
