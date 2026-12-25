//! The batch orchestrator (`04-data-flow.md` lifecycle 1).
//!
//! One modeled rectangle evolves before sequential preparation slices feed the
//! shared annual solve and immutable area composition. Publication boundaries
//! do not constrain terrain evolution; slicing order never changes its physical
//! state. Manifest publication is the final successful operation.

pub(crate) mod annual_source;
pub(crate) mod child_links;
mod ecology9;
mod error;
mod final_writes;
mod fine_delivery;
pub mod fine_formation;
pub mod fine_input;
mod fine_materials;
pub mod fine_source;
mod fine_valleys;
mod fine_world;
pub use fine_delivery::{
    generate_world_with_fine_recipe, generate_world_with_fine_source, FineDeliveryLimits,
    FineRecipe,
};
use fine_input::FineInputError;
pub(crate) mod flow_disk;
mod generation_limits;
pub(crate) mod global_output;
pub(crate) mod prepared_files;
pub(crate) mod publication;
pub(crate) mod routing_disk;
pub(crate) mod shared_solve;
mod water_forms;

use crate::area::prepare::{prepare_area_terrain, SharedTerrain};
use crate::continent::{
    aridity::climate_recipe7,
    climate::{climate, climate_smoothed_rain},
    climate9::climate_recipe9,
    generate_continent_attempt,
    hydrology::{extract_rivers, hydrology},
    Continent, ContinentGrid,
};
use crate::formation::water::WaterFeatures;
use crate::hydrology::fine_flow::FlowStore;
use crate::hydrology::physics::SolvePhysics;
use crate::hydrology::routing::RoutingStore;
pub use crate::hydrology::types::HydrologyLimits;
use crate::hydrology::{area_output, final_index, prepared_codec, prepared_domain, routing, types};
use publication::{PublicationError, WorldOutput};
use std::{fs::File, path::Path};
use tektomancer_core::{
    FineTerrainDescriptor, GenerateConfig, Manifest, TerrainFileReader, ValidationStats,
    FORMAT_VERSION,
};
use thiserror::Error;

pub use error::GenError;
use error::{publication_error, write_error};
use final_writes::{create_private, write_area, write_continent, AreaForms, FinalWrites};

/// Validation rerolls before the batch gives up (`logic/01` §Q9).
const CONTINENT_ATTEMPTS: u8 = 5;

/// Acceptable land fraction, per mille (`logic/01` step 9).
const LAND_FRACTION_GATE: std::ops::RangeInclusive<u16> = 250..=900;

/// The step-9 land gate (`logic/01` §Q9): the candidate's land fraction, or
/// the check it fails.
fn land_gate(candidate: &ContinentGrid) -> Result<u16, String> {
    let land = candidate.land_fraction_permille();
    if LAND_FRACTION_GATE.contains(&land) {
        Ok(land)
    } else {
        Err(format!(
            "land fraction {land} per mille outside {}..={}",
            LAND_FRACTION_GATE.start(),
            LAND_FRACTION_GATE.end()
        ))
    }
}

/// The step-9 river gate (`logic/01` §Q9, feature 03 §Q7): a continent
/// needs at least one major river that reaches the sea, i.e. one whose
/// `feeds` is `None` rather than a downstream junction.
fn river_gate(rivers: &[tektomancer_core::ContinentRiver]) -> Result<(), String> {
    if rivers.iter().any(|r| r.feeds.is_none()) {
        Ok(())
    } else {
        Err("no major river reaches the sea".to_owned())
    }
}

/// Runs the whole batch and stamps the manifest.
///
/// # Errors
/// See [`GenError`].
pub fn generate_world(seed: u64, config: GenerateConfig, out: &Path) -> Result<Manifest, GenError> {
    generate_world_with_limits(seed, config, out, HydrologyLimits::default())
}

/// Runs the same deterministic batch with explicit offline-generation resource limits.
/// Limits only admit work or return an error; they never change the physical result.
///
/// # Errors
/// See [`GenError`]. Admission happens before output creation; later failures leave
/// an incomplete output without its manifest, requiring the existing clean rerun.
pub fn generate_world_with_limits(
    seed: u64,
    config: GenerateConfig,
    out: &Path,
    limits: HydrologyLimits,
) -> Result<Manifest, GenError> {
    generate_world_inner(seed, config, out, limits, None, None)
}

/// Generate a complete world from one finalized canonical fine terrain.
///
/// This opt-in source path preserves its raw heights: it applies neither the
/// legacy detail source nor the legacy 160-step evolution. Climate, continent
/// drainage and prepared area heights all sample the supplied field. The caller
/// must supply the file produced by `fine_source::generate` for this seed,
/// configuration, recipe version and attempt, declared in `descriptor`. The
/// file checksum binds geometry and heights; it does not verify that provenance.
/// A rejected field is an error, never a reroll to
/// a different terrain source. The accepted field is copied into the world,
/// with each area's river and lake forms if formation shaped any in this run
/// (`areas/<ax>_<ay>/water.bin`, logic/02 §world-water).
///
/// # Errors
/// Source coverage/checksum, resource, continent validation or hydrology failures
/// leave no completed manifest. Occupied output directories are never replaced.
pub fn generate_world_from_formed_terrain(
    seed: u64,
    descriptor: FineTerrainDescriptor,
    config: GenerateConfig,
    source: &Path,
    out: &Path,
    limits: HydrologyLimits,
    water: Option<&WaterFeatures>,
) -> Result<Manifest, GenError> {
    if !(1..=tektomancer_core::FINE_TERRAIN_LATEST_RECIPE_VERSION)
        .contains(&descriptor.recipe_version)
    {
        return Err(GenError::Validation {
            check: "unsupported fine terrain source recipe".into(),
        });
    }
    let fine = Some((source, descriptor));
    generate_world_inner(seed, config, out, limits, fine, water)
}

fn generate_world_inner(
    seed: u64,
    config: GenerateConfig,
    out: &Path,
    limits: HydrologyLimits,
    fine: Option<(&Path, FineTerrainDescriptor)>,
    water: Option<&WaterFeatures>,
) -> Result<Manifest, GenError> {
    // Every rule below that depends on the terrain recipe reads this version;
    // zero is legacy terrain.
    let recipe = fine.map_or(0, |(_, descriptor)| descriptor.recipe_version);
    let fine_admission = fine
        .map(|(path, _)| fine_world::admit(path, config, limits))
        .transpose()?;
    let limits = fine_admission.as_ref().map_or(limits, |a| a.remaining);
    let admission = generation_limits::admit(config, &WorldOutput::scratch_path(out), limits)?;
    let mut writes = FinalWrites {
        bytes: 0,
        operations: 0,
        byte_limit: admission.reservations.final_io_bytes,
        operation_limit: u128::from(admission.reservations.final_io_operations),
    };
    // The fixed-size manifest and transaction names have a conservative1MiB
    // payload allowance;16 requested API calls cover reservation and publication.
    // This is admitted before creating output and retained through the final commit.
    writes.charge(1 << 20, 16)?;
    let output = WorldOutput::begin(out).map_err(publication_error)?;
    let mut fine_reader = match (fine, &fine_admission) {
        (Some((path, _)), Some(admission)) => Some(fine_world::copy_and_open(
            path, &output, out, config, admission,
        )?),
        _ => None,
    };
    let preparation_bytes = admission.reservations.continent_preparation_bytes;
    let (continent, land, rivers) = accept_continent(
        seed,
        config,
        recipe,
        fine_reader.as_mut(),
        preparation_bytes,
    )?;

    // Prepare every modeled cell, including cropped physical fringe tiles. Final
    // workers consume the completed shared state and never read another area's output.
    let prepared_dir = output.scratch().join("prepared");
    let solve_dir = output.scratch().join("solve");
    create_private(&prepared_dir)?;
    create_private(&solve_dir)?;
    let terrain = if let Some(reader) = &mut fine_reader {
        SharedTerrain::from_heights(
            admission.domain,
            fine_input::prepared_heights(reader, config, preparation_bytes)?,
        )?
    } else {
        SharedTerrain::build(seed, &continent, admission.domain)?
    };
    drop(fine_reader);
    let mut writer =
        prepared_files::PreparedWriter::new(&prepared_dir, admission.domain, admission.prepared)?;
    for entry in admission.domain.entries() {
        let prepared = prepare_area_terrain(&terrain, &continent, entry.area, entry.valid)?;
        writer.write(&prepared)?;
    }
    drop(terrain);
    let mut prepared = writer.finish()?;
    let mut shared = shared_solve::solve_with(
        &mut prepared,
        &continent.grid,
        &continent.climate,
        config,
        &solve_dir,
        admission.shared,
        SolvePhysics::for_recipe(recipe),
    )?;
    if shared.routing.extent() != admission.extent || shared.flow.extent() != admission.extent {
        return Err(GenError::AdmittedDomain);
    }
    let index = final_index::build(
        &mut shared.routing,
        &mut shared.flow,
        admission.domain.hydrology(),
        &shared.nodes,
        &shared.solution.leaf_net,
        admission.index,
    )
    .map_err(GenError::Index)?;

    // Where the world lies for the climate-to-biome rules (the manifest's
    // `biome_frame`): recipe 9 shifts its tree and snow lines with latitude.
    let band = config.latitude_band();
    let biome_frame = tektomancer_core::biome::Frame::new(
        band.south_deg,
        band.north_deg,
        config.size_km().height.saturating_mul(10),
    )
    .with_seasons(recipe >= 9);
    let mut forms = water
        .map(|features| AreaForms::open(features, recipe, out))
        .transpose()?;
    let mut area_count = 0;
    for area in config.area_coords() {
        let tile = prepared.tile(area)?;
        let (mut cells, objects) = area_output::compose_recipe(
            tile,
            &mut shared.routing,
            &mut shared.flow,
            &index,
            &shared.lakes,
            admission.area,
            recipe,
        )
        .map_err(GenError::Area)?;
        // Ground ecology (moisture, canopy, cover) reads only saved climate,
        // relief and drainage, so it applies to legacy terrain as well as to
        // fine recipe >= 4. Fine recipes 1-3 replay their published bytes and
        // keep the grass/marsh-only composition (logic/02 §ground material).
        if recipe == 0 || recipe >= 4 {
            fine_materials::apply(&mut cells, seed, area, recipe, biome_frame);
        }
        write_area(area, &cells, &objects, &output, &mut writes)?;
        if let Some(forms) = &mut forms {
            forms.add(area, &cells, &objects, &shared.lakes);
        }
        area_count += 1;
    }
    if let Some(forms) = forms {
        forms.write(&output, &mut writes)?;
    }
    writes.global(&shared, &index)?;
    global_output::write(&output, &mut shared, &index)?;
    // Completed flow/receiver caches and all file readers must close before scratch
    // cleanup and the final manifest rename, including on Windows hosts.
    shared
        .routing
        .flush()
        .map_err(shared_solve::SharedError::Routing)?;
    shared
        .flow
        .flush()
        .map_err(shared_solve::SharedError::FlowStore)?;
    drop(shared);
    drop(prepared);
    drop(index);

    let river_count = u32::try_from(rivers.len()).unwrap_or(u32::MAX);
    write_continent(&continent, rivers, &output, &mut writes)?;
    // The manifest is written last, as the completion stamp.
    let manifest = Manifest {
        fine_terrain: fine.map(|(_, descriptor)| descriptor),
        format_version: FORMAT_VERSION,
        arda_version: env!("CARGO_PKG_VERSION").to_owned(),
        seed,
        config,
        areas_wide: config.areas_wide(),
        areas_high: config.areas_high(),
        stats: ValidationStats {
            land_fraction_permille: land,
            area_count,
            settlement_count: 0,
            named_river_count: 0,
            river_count,
        },
    };
    output.commit(&manifest).map_err(publication_error)?;
    Ok(manifest)
}

/// Tier 1: the first candidate continent past the step-9 gates, with its land
/// fraction and rivers (`logic/01` §Q9).
///
/// Legacy terrain rerolls deterministically; a supplied fine terrain is its
/// one candidate. Climate, hydrology and rivers are pure functions of the
/// grid, so what the river gate inspects is what the areas and the continent
/// layer then use, with no second computation.
fn accept_continent(
    seed: u64,
    config: GenerateConfig,
    recipe: u16,
    mut fine: Option<&mut TerrainFileReader<File>>,
    preparation_bytes: u64,
) -> Result<(Continent, u16, Vec<tektomancer_core::ContinentRiver>), GenError> {
    let band = config.latitude_band();
    let attempts = if fine.is_some() {
        1
    } else {
        CONTINENT_ATTEMPTS
    };
    let mut last_check = String::new();
    for attempt in 0..attempts {
        let grid = match &mut fine {
            Some(reader) => fine_input::continent(reader, config, preparation_bytes)?,
            None => generate_continent_attempt(seed, config, attempt),
        };
        let land = match land_gate(&grid) {
            Ok(land) => land,
            Err(check) => {
                last_check = check;
                continue;
            }
        };
        let climate = match recipe {
            // logic/01 §recipe-9 climate: steady-state rain sweeps.
            9.. => climate_recipe9(&grid, band),
            // logic/01 §Q6 subtropical highs (recipe 7): the dry Hadley belt.
            7 | 8 => climate_recipe7(&grid, band),
            5 | 6 => climate_smoothed_rain(&grid, band),
            _ => climate(&grid, band),
        };
        let hydrology = hydrology(&grid, &climate);
        let rivers = extract_rivers(&grid, &hydrology);
        match river_gate(&rivers) {
            Ok(()) => {
                let continent = Continent {
                    grid,
                    climate,
                    hydrology,
                };
                return Ok((continent, land, rivers));
            }
            Err(check) => last_check = check,
        }
    }
    Err(GenError::Validation {
        check: format!("{last_check} after {attempts} candidate(s)"),
    })
}

#[cfg(test)]
pub(crate) mod tests;
