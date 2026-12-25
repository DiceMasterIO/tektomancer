//! Recipe-9 world ecology: the shared climate-to-biome rules
//! (`tektomancer_core::biome`) at the world's latitude (logic/02 §ground material,
//! recipe 9; review §4 item 6).
//!
//! What changes against recipes 4–8 ([`super::fine_materials`]):
//!
//! - Tree growth follows the shared tree line, which moves colder poleward
//!   of 45°, so a high-latitude world grows boreal forest below -4 °C
//!   (review 3.2-8).
//! - Ice is the ground under the full snow line, at any height, not only
//!   above 3,000 m (review 3.2-8).
//! - Rock is the shared bare-rock exposure with vegetation as a co-equal
//!   input: the canopy the climate supports holds soil on steeper ground,
//!   and the same exposure thins the canopy, so the tactical refiner draws
//!   rock exactly where this classification does (review 3.4-2).
//! - Shade favours the slope facing away from the sun in either hemisphere,
//!   read from the continuous aspect (review 3.2-7).
//! - Soil patchiness comes from rotated, phase-offset noise, not
//!   axis-aligned lattices (review 3.2-11).
//! - Wetness is the smoothed, halo-read index the area composition stored
//!   (`area::fields9`, review 3.2-16); it is not recomputed here.

use super::fine_materials::{settle, SEED_BROAD, SEED_LOCAL};
use crate::noise::rotated_noise;
use tektomancer_core::biome::{aspect, climate, ground, Frame, ONE};
use tektomancer_core::{Cell, Cover};

/// Derives moisture, canopy and cover of a land cell at absolute cell
/// `(gx, gy)` of a world placed by `frame`.
pub(super) fn derive(cell: &mut Cell, seed: u64, gx: i32, gy: i32, frame: Frame) {
    let lat = frame.latitude_mdeg(i64::from(gy));
    let lines = frame.lines(lat);
    let temp = i32::from(cell.temperature.raw());
    let mi = climate::moisture_index_q8(i32::from(cell.rainfall.raw()), temp);
    let broad = rotated_noise(seed ^ SEED_BROAD, i64::from(gx), i64::from(gy), 128, 0);
    let local = rotated_noise(seed ^ SEED_LOCAL, i64::from(gx), i64::from(gy), 40, 1);
    let soil = broad * 18 / 32_768 + local * 8 / 32_768;
    cell.moisture = u8::try_from((35 + mi * 120 / 256 + soil).clamp(1, 255)).unwrap_or(u8::MAX);

    let growth = lines.growth_q12(i64::from(temp));
    let tl = i32::try_from(growth * 255 / ONE).unwrap_or(0);
    let wl = i32::try_from(ground::water_limit_q12(mi) * 255 / ONE).unwrap_or(0);
    let potential = tl * wl / 255 * 210 / 255;
    let patch = (broad * 145 + local * 60) / 32_768;
    // Dry country keeps denser woods on the slope facing away from the sun.
    let pole = -aspect::sunward_q12(cell.aspect_deg, lat);
    let shade = if cell.slope_milli_deg >= 1_000 && mi < 256 {
        i32::try_from(pole * 22 / ONE).unwrap_or(0)
    } else {
        0
    };
    let canopy0 = (potential + patch * tl * wl / (255 * 255) + shade).clamp(0, 255);
    let exposure = ground::rock_q12(
        i64::from(cell.slope_milli_deg),
        i64::from(canopy0) * ONE / 255,
        growth,
    );
    let canopy = i32::try_from(i64::from(canopy0) * (ONE - exposure) / ONE).unwrap_or(0);
    let barren = if exposure >= ground::ROCK_COVER_Q12 {
        Some(Cover::Rock)
    } else if temp <= lines.snow.1 {
        Some(Cover::Ice)
    } else {
        None
    };
    settle(cell, barren, mi, canopy);
}
