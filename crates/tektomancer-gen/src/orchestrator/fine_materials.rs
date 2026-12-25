//! World ecology derived from saved climate, water and relief.
//!
//! This runs after the shared physical water solve, so the stored material
//! fields describe the same terrain and drainage that Atlas later displays.
//! All variation is deterministic in absolute cell coordinates; area borders
//! do not introduce a new random seed or a rectangular colour boundary.

use crate::noise::value_noise;
use tektomancer_core::biome::{climate, ground};
use tektomancer_core::{AreaCells, AreaCoord, Cell, CellCoord, Cover, TerrainKind, AREA_CELLS};

/// Seeds of the broad and local waves of soil patchiness, for every recipe.
pub(super) const SEED_BROAD: u64 = 0x6c41_1f7e_8bce_029d;
pub(super) const SEED_LOCAL: u64 = 0xc193_4af2_119b_6e7d;

/// Populate material fields (moisture, wetness, canopy, cover) for legacy
/// terrain and fine recipe >= 4. Recipe 9 and later use the shared
/// climate-to-biome rules at the world's latitude ([`super::ecology9`]);
/// earlier recipes and legacy terrain (`recipe` 0) replay their bytes.
pub(super) fn apply(
    cells: &mut AreaCells,
    seed: u64,
    area: AreaCoord,
    recipe: u16,
    frame: tektomancer_core::biome::Frame,
) {
    let ox = area.x * i32::from(AREA_CELLS);
    let oy = area.y * i32::from(AREA_CELLS);
    for y in 0..AREA_CELLS {
        for x in 0..AREA_CELLS {
            let Some(at) = CellCoord::new(x, y) else {
                continue;
            };
            let mut cell = *cells.get(at);
            if cell.terrain == TerrainKind::Land {
                let (gx, gy) = (ox + i32::from(x), oy + i32::from(y));
                if recipe >= 9 {
                    super::ecology9::derive(&mut cell, seed, gx, gy, frame);
                } else {
                    derive(&mut cell, seed, gx, gy);
                }
                cells.set(at, cell);
            }
        }
    }
}

fn derive(cell: &mut Cell, seed: u64, gx: i32, gy: i32) {
    // TWI is logarithmic in contributing area and inverse slope. The previous
    // division by milli-degrees pinned almost every flat plain cell to 255.
    let area_log = i32::try_from(cell.drainage_area_cells.max(1).ilog2()).unwrap_or(31);
    let slope_log = i32::try_from(u32::from(cell.slope_milli_deg.max(50)).ilog2()).unwrap_or(16);
    let wetness = (28 + area_log * 15 + (10 - slope_log) * 16).clamp(0, 255);
    cell.wetness = u8::try_from(wetness).unwrap_or(u8::MAX);

    // A simple annual water balance: rainfall relative to temperature-driven
    // evaporation demand. A given rainfall is thus wetter in a cold valley
    // than on a warm plain, as the capstone geography model requires.
    let moisture_index_q8 = climate::moisture_index_q8(
        i32::from(cell.rainfall.raw()),
        i32::from(cell.temperature.raw()),
    );
    // Fine plains can have nearly level beds. Their D8 contributing areas and
    // height-above-river ownership then form artificial straight polygons.
    // Keep those measurements in the saved cell, but do not paint them across
    // the vegetation map. Slowly varying soil patchiness is independent of
    // routing and remains continuous at area boundaries.
    let broad = value_noise(seed ^ SEED_BROAD, gx, gy, 128);
    let local = value_noise(seed ^ SEED_LOCAL, gx, gy, 40);
    let soil_variation = broad * 18 / 32_768 + local * 8 / 32_768;
    // Zero marks older cells without ecology. An arid recipe-4 land cell uses
    // one so Atlas still displays dry ground rather than its old green tint.
    cell.moisture =
        u8::try_from((35 + moisture_index_q8 * 120 / 256 + soil_variation).clamp(1, 255))
            .unwrap_or(u8::MAX);

    // Independent growth limits keep forests off cold summits, thin soils and
    // arid ground. Slow absolute-coordinate noise creates clearings and cores
    // large enough to remain legible in a world overview.
    let (t0, t1) = climate::TREE_LIMIT_V8_CENTI;
    let temperature_limit =
        ((i32::from(cell.temperature.raw()) - t0) * 255 / (t1 - t0)).clamp(0, 255);
    let water_limit = ((moisture_index_q8 - ground::CANOPY_DRY_Q8) * 255
        / ground::CANOPY_WET_SPAN_Q8)
        .clamp(0, 255);
    let slope_limit = ((44_000 - i32::from(cell.slope_milli_deg)) * 255 / 12_000).clamp(0, 255);
    let potential = temperature_limit * water_limit / 255 * slope_limit / 255 * 210 / 255;
    let patch = (broad * 145 + local * 60) / 32_768;
    let aspect = i32::from(cell.aspect_deg);
    let northness = if aspect <= 180 {
        90 - aspect
    } else {
        aspect - 270
    };
    let shade_bonus = if cell.slope_milli_deg >= 1_000 && moisture_index_q8 < 256 {
        northness * 22 / 90
    } else {
        0
    };
    let canopy = (potential + patch * temperature_limit * water_limit / (255 * 255) + shade_bonus)
        .clamp(0, 255);

    let height_m = cell.height.raw() / 1_000;
    let barren =
        if height_m > ground::ICE_V8_HEIGHT_M && cell.temperature.raw() < ground::ICE_V8_CENTI {
            Some(Cover::Ice)
        } else if cell.slope_milli_deg > ground::ROCK_V8_MILLI
            || (cell.slope_milli_deg > ground::COLD_ROCK_V8_MILLI
                && cell.temperature.raw() < ground::COLD_ROCK_V8_CENTI)
        {
            Some(Cover::Rock)
        } else {
            None
        };
    settle(cell, barren, moisture_index_q8, canopy);
}

/// Stores the canopy and cover of a land cell: `barren` ice or rock, which
/// keeps no canopy, or else what the climate grows there.
pub(super) fn settle(cell: &mut Cell, barren: Option<Cover>, moisture_index_q8: i32, canopy: i32) {
    if let Some(cover) = barren {
        cell.cover = cover;
        cell.forest_density = 0;
        return;
    }
    // Floodplain marsh keeps its canopy: riparian ground is among the greenest
    // on a plain, and marsh ownership steps with D8 height above the river.
    cell.forest_density = u8::try_from(canopy.clamp(0, 255)).unwrap_or(u8::MAX);
    cell.cover = if cell.cover == Cover::Marsh && cell.moisture >= ground::MARSH_MOISTURE {
        Cover::Marsh
    } else if moisture_index_q8 < ground::BARE_BELOW_Q8 {
        Cover::Bare
    } else if canopy >= ground::FOREST_CANOPY {
        Cover::Forest
    } else if moisture_index_q8 < ground::SCRUB_BELOW_Q8
        && cell.temperature.raw() > ground::SCRUB_ABOVE_CENTI
    {
        Cover::Scrub
    } else {
        Cover::Grass
    };
}

#[cfg(test)]
mod tests;
