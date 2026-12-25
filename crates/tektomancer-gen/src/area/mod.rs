//! Area generation (`logic/02`).
//!
//! The normative rules are the artifact's own sections; this module
//! implements Relief and Water. Climate, vegetation, settlement, land use,
//! and roads arrive at build-order step 5.

pub(crate) mod evolution;
pub mod fields;
pub mod fields9;
mod mfd;
pub(crate) mod prepare;
pub mod shared_compose;
pub mod temperature;

use crate::continent::{surface::abs_cell, Continent};
use crate::hydrology::budget::BudgetError;
use crate::noise::weight;
use tektomancer_core::{AreaCoord, DischargeMilli, AREA_CELLS};

const N: i32 = AREA_CELLS as i32;

/// The continent's 1 km rainfall on every 100 m cell of `area`,
/// smoothstep-bilinear (feature 03 §Q4): straight bilinear interpolation
/// would print the kilometre grid. Outside the continent its edge repeats.
#[must_use]
pub fn area_rainfall(continent: &Continent, area: AreaCoord) -> Vec<u16> {
    let rain =
        |kx: i32, ky: i32| i64::from(continent.climate.rainfall[continent.grid.index(kx, ky)]);
    let mut out = Vec::with_capacity(usize::from(AREA_CELLS) * usize::from(AREA_CELLS));
    for y in 0..AREA_CELLS {
        for x in 0..AREA_CELLS {
            let (ax, ay) = abs_cell(area, x, y);
            let (kx, ky) = (ax.div_euclid(10), ay.div_euclid(10));
            let (fx, fy) = (weight(ax.rem_euclid(10), 10), weight(ay.rem_euclid(10), 10));
            let row = |ky: i32| {
                let (west, east) = (rain(kx, ky), rain(kx + 1, ky));
                west + (((east - west) * fx) >> 16)
            };
            let (top, bottom) = (row(ky), row(ky + 1));
            let v = top + (((bottom - top) * fy) >> 16);
            out.push(u16::try_from(v.clamp(0, i64::from(u16::MAX))).unwrap_or(u16::MAX));
        }
    }
    out
}

/// Channel width from discharge (artifact, Water).
///
/// "Width grows with the square root of discharge — a stream carrying one
/// cubic metre a second is about four metres wide, a river carrying
/// twenty-five is twenty." So `w = 4 * sqrt(Q)` metres, returned in
/// decimetres.
pub fn channel_width_dm(discharge: DischargeMilli) -> Result<u32, BudgetError> {
    tektomancer_core::hydrology::channel_width_dm(discharge)
        .ok_or(BudgetError::Overflow("physical channel width"))
}
