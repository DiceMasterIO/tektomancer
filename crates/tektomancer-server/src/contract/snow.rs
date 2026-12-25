//! Perennial snow proxy (contract §snow). Tektomancer does not simulate snowpack.
//!
//! The rule mirrors the Atlas formed renderer (`logic/04` §atlas-formed snow,
//! `tektomancer-render/src/atlas/formed.rs`) so maps and tactical content agree:
//!
//! 1. Permanent-ice cover is fully snowed; open water (sea, lake) never is.
//! 2. Otherwise cover ramps in with smoothstep as the mean annual temperature
//!    falls from −4 °C to −7 °C (the Alpine equilibrium line sits near −5 °C).
//! 3. Steep ground sheds snow: cover is scaled by `1 − 0.75 · smoothstep`
//!    of the slope gradient from 0.7 (35°) to 1.3 (52.4°).
//! 4. Altitude enters through the standard 6.5 °C/km lapse rate: the peak
//!    fraction re-evaluates rule 2 at the highest fine-terrain point in the
//!    footprint, and the snowline is the lapse-adjusted −5.5 °C altitude.
//! 5. The lapse starts from the surface the saved temperature describes:
//!    sea cells store sea-surface temperature (`tektomancer-gen` `area::temperature`
//!    applies marine lapse at sea level), so their snowline is measured from
//!    sea level, never from the seafloor (integration plan I26).

use super::SnowSample;
use tektomancer_core::biome::{climate, Lines};
use tektomancer_core::{Cover, TerrainKind};

/// Environmental lapse rate, °C per metre of ascent.
pub const LAPSE_C_PER_M: f64 = 0.0065;
/// Mean annual temperature where snow starts, °C (the shared snow line,
/// `tektomancer_core::biome::climate::SNOW_START_CENTI`).
pub const SNOW_START_C: f64 = climate::SNOW_START_CENTI as f64 / 100.0;
/// Mean annual temperature of full snow cover, °C.
pub const SNOW_FULL_C: f64 = climate::SNOW_FULL_CENTI as f64 / 100.0;
/// Temperature reported as the snowline, °C (the ramp midpoint).
pub const SNOWLINE_C: f64 = (SNOW_START_C + SNOW_FULL_C) / 2.0;
/// Sea level, metres: the reference surface of sea cells' temperature.
pub const SEA_LEVEL_M: f64 = 0.0;

fn fraction_at(lines: Lines, temperature_c: f64, slope_deg: f64) -> f64 {
    let gradient = slope_deg.to_radians().tan();
    lines.snow_by_gradient(temperature_c, gradient)
}

/// Evaluates the proxy for a node at `height_m` with the saved climate,
/// under the snow line `lines` (a recipe-9 world's line at the cell's
/// latitude, `tektomancer_core::biome::Lines::at`); the reported snowline height is
/// the lapse-adjusted midpoint of that line. `peak_m` is the highest
/// fine-terrain point of the footprint, when known.
#[must_use]
pub fn snow_under(
    lines: Lines,
    (cover, terrain): (Cover, TerrainKind),
    temperature_c: f64,
    height_m: f64,
    slope_deg: f64,
    peak_m: Option<f64>,
) -> SnowSample {
    let surface_m = if terrain == TerrainKind::Sea {
        SEA_LEVEL_M
    } else {
        height_m
    };
    let mid_c = if lines == Lines::LEGACY {
        SNOWLINE_C
    } else {
        f64::from(lines.snow.0 + lines.snow.1) / 200.0
    };
    let snowline_m = surface_m + (temperature_c - mid_c) / LAPSE_C_PER_M;
    let rule = |t: f64| match (cover, terrain) {
        (Cover::Ice, _) => 1.0,
        (_, TerrainKind::Sea | TerrainKind::Lake) => 0.0,
        _ => fraction_at(lines, t, slope_deg),
    };
    let fraction = rule(temperature_c);
    let peak_fraction = peak_m.map(|peak| {
        let rise = (peak - height_m).max(0.0);
        rule(temperature_c - rise * LAPSE_C_PER_M).max(fraction)
    });
    SnowSample {
        fraction,
        peak_fraction,
        perennial: cover == Cover::Ice || fraction >= 0.5,
        snowline_m,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Cover::{Bare, Grass, Ice, Rock};
    use TerrainKind::{Lake, Land, Sea};

    /// The fixture worlds have no snow. A place is °C, metres, degrees and
    /// the peak's metres above it; its snow the fraction there, that of the
    /// peak and the snowline.
    #[test]
    fn snow_follows_cold_slope_and_height() {
        let snow = |lines, ground, [t, height, slope, rise]: [f64; 4]| {
            let s = snow_under(lines, ground, t, height, slope, Some(height + rise));
            assert_eq!(s.perennial, s.fraction >= 0.5);
            let shown = [s.fraction, s.peak_fraction.unwrap(), s.snowline_m];
            shown.map(|v| (v * 100.0).round() / 100.0)
        };
        for (ground, place, expected) in [
            ((Grass, Land), [12.0, 200.0, 2.0, 0.0], [0.0, 0.0, 2892.31]),
            ((Bare, Land), [-5.5, 3e3, 0.0, 0.0], [0.5, 0.5, 3000.0]),
            ((Rock, Land), [-9.0, 3600.0, 10.0, 0.0], [1.0, 1.0, 3061.54]),
            ((Rock, Land), [-9.0, 3e3, 60.0, 0.0], [0.25, 0.25, 2461.54]),
            ((Ice, Land), [3.0, 100.0, 0.0, 0.0], [1.0, 1.0, 1407.69]),
            ((Grass, Land), [-3.5, 2e3, 5.0, 800.0], [0.0, 1.0, 2307.69]),
            ((Bare, Land), [-5.5, 3e3, 0.0, -100.0], [0.5, 0.5, 3000.0]),
            // The sea's temperature is that of its surface, not of its floor.
            ((Bare, Sea), [-20.0, -3e3, 0.0, 0.0], [0.0, 0.0, -2230.77]),
            ((Bare, Lake), [-20.0, 400.0, 0.0, 0.0], [0.0, 0.0, -1830.77]),
        ] {
            assert_eq!(snow(Lines::LEGACY, ground, place), expected);
        }
        // At 65 degrees north snow starts at -12 °C.
        let north = snow(Lines::at(65_000), (Grass, Land), [-9.0, 300.0, 2.0, 0.0]);
        assert_eq!(north, [0.0, 0.0, 992.31]);
        let unknown = snow_under(Lines::LEGACY, (Rock, Land), 0.0, 0.0, 0.0, None);
        assert_eq!(unknown.peak_fraction, None);
    }
}
