//! Opt-in fine source selection and recipe-4 valley formation before publication.

use super::{
    climate, climate_smoothed_rain, extract_rivers, fine_formation, fine_input, fine_source,
    fine_valleys, fine_world, generate_world_from_formed_terrain, generation_limits, hydrology,
    land_gate, river_gate, write_error, GenError, HydrologyLimits, WorldOutput, CONTINENT_ATTEMPTS,
};
use crate::continent::{
    generate_continent_attempt_fine, generate_continent_attempt_formed, ContinentGrid,
};
use crate::formation;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use tektomancer_core::{FineTerrainDescriptor, GenerateConfig, Manifest};

/// Separate source and world resource ceilings. The source's fixed five
/// attempts have bounded dimensions/file bytes, but their spectral work is not
/// charged to the world's hydrology-operation counter.
#[derive(Debug, Clone, Copy)]
pub struct FineDeliveryLimits {
    /// Per-attempt source RAM and finalized file ceiling.
    pub source: fine_source::FineSourceLimits,
    /// World admission after reserving raw and formed source file staging.
    pub world: HydrologyLimits,
}

impl Default for FineDeliveryLimits {
    fn default() -> Self {
        // Fine recipe 4 has substantially more resolved closed terminals than
        // the legacy source. This capacity exceeds the 194,453 counted in the
        // seed-42 500 x 1000 km routing authority, with about 29% headroom.
        let world = HydrologyLimits {
            max_closed_leaves: 250_000,
            ..HydrologyLimits::default()
        };
        Self {
            source: fine_source::FineSourceLimits {
                max_ram_bytes: 16 * 1024 * 1024 * 1024,
                max_file_bytes: 4 * 1024 * 1024 * 1024,
            },
            world,
        }
    }
}

struct SourceStage {
    path: PathBuf,
    removed: bool,
}

impl SourceStage {
    fn create(out: &Path) -> Result<Self, GenError> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = out
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent).map_err(|source| write_error(parent, source))?;
        for _ in 0..32 {
            let path = parent.join(format!(
                ".tektomancer-fine-source-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => {
                    return Ok(Self {
                        path,
                        removed: false,
                    })
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(source) => return Err(write_error(&path, source)),
            }
        }
        Err(GenError::Validation {
            check: "no unused private fine-source staging name".into(),
        })
    }

    fn source(&self) -> PathBuf {
        self.path.join("candidate.terrain")
    }

    fn valleys(&self) -> PathBuf {
        self.path.join("candidate-valleys.terrain")
    }

    fn remove(mut self) -> Result<(), GenError> {
        fs::remove_dir_all(&self.path).map_err(|source| write_error(&self.path, source))?;
        self.removed = true;
        Ok(())
    }
}

impl Drop for SourceStage {
    fn drop(&mut self) {
        if !self.removed {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

fn refuse_occupied(out: &Path) -> Result<(), GenError> {
    if !out.exists() {
        return Ok(());
    }
    let mut entries = fs::read_dir(out).map_err(|source| write_error(out, source))?;
    if entries
        .next()
        .transpose()
        .map_err(|source| write_error(out, source))?
        .is_some()
    {
        return Err(GenError::OutputNotEmpty {
            dir: out.display().to_string(),
        });
    }
    Ok(())
}

/// Canonical fine terrain recipe produced by [`generate_world_with_fine_recipe`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FineRecipe {
    /// Recipe 4: spectral source plus carved bent valleys (exact replay).
    Valleys,
    /// Recipe 7: recipe 6 plus climate (runoff-weighted channels, arid
    /// endorheic basins with terminal lakes and playas).
    Formation,
    /// Recipe 6: multi-resolution stream-power formation with
    /// margins, coasts and water forms (logic/02 §fine-formation), as v0.2
    /// shipped it.
    FormationV6,
    /// Recipe 5: stream-power formation exactly as v0.1 shipped it.
    FormationV5,
    /// Recipe 8 (opt-in): recipe 7 plus plains (alluvial valley floors
    /// scaled to discharge; logic/02 §fine-formation plains).
    FormationV8,
    /// Recipe 9, the default: recipe 7 plus the 2026-10 review corrections
    /// to formation, climate and hydrology (logic/02 §fine-formation recipe
    /// 9).
    FormationV9,
}

impl FineRecipe {
    /// The recipe new worlds use ([`tektomancer_core::FINE_TERRAIN_RECIPE_VERSION`]):
    /// recipe 9 ([`Self::FormationV9`]).
    pub const DEFAULT: Self = Self::FormationV9;

    /// The manifest `recipe_version` this recipe records.
    #[must_use]
    pub const fn version(self) -> u16 {
        match self.formation() {
            None => 4,
            Some(formation) => formation.version(),
        }
    }

    /// The recipe that generates `recipe_version`, if this build has one
    /// (recipes 4 to 9).
    #[must_use]
    pub const fn from_version(recipe_version: u16) -> Option<Self> {
        match recipe_version {
            4 => Some(Self::Valleys),
            5 => Some(Self::FormationV5),
            6 => Some(Self::FormationV6),
            7 => Some(Self::Formation),
            8 => Some(Self::FormationV8),
            9 => Some(Self::FormationV9),
            _ => None,
        }
    }

    /// The formation rule set, for the stream-power recipes.
    const fn formation(self) -> Option<formation::Recipe> {
        match self {
            Self::Valleys => None,
            Self::FormationV5 => Some(formation::Recipe::V5),
            Self::FormationV6 => Some(formation::Recipe::V6),
            Self::Formation => Some(formation::Recipe::V7),
            Self::FormationV8 => Some(formation::Recipe::V8),
            Self::FormationV9 => Some(formation::Recipe::V9),
        }
    }
}

/// Generate one default-recipe (9) world; see
/// [`generate_world_with_fine_recipe`].
///
/// # Errors
/// As [`generate_world_with_fine_recipe`].
pub fn generate_world_with_fine_source(
    seed: u64,
    config: GenerateConfig,
    out: &Path,
    limits: FineDeliveryLimits,
) -> Result<Manifest, GenError> {
    generate_world_with_fine_recipe(seed, config, out, limits, FineRecipe::DEFAULT)
}

/// Generate one world from the first of five deterministic, validated fine
/// sources of the requested recipe. Rejected candidates
/// never touch the final world directory.
/// No failed candidate falls back to legacy terrain.
///
/// The staged source is private and deleted after success or on ordinary error;
/// a process crash may leave its named staging directory for manual removal.
/// World failure retains the existing partial-output clean-rerun contract.
///
/// # Errors
/// Returns source admission/generation, continent gate, world admission, or
/// publication errors without silently changing the seed, recipe, or limits.
pub fn generate_world_with_fine_recipe(
    seed: u64,
    config: GenerateConfig,
    out: &Path,
    limits: FineDeliveryLimits,
    recipe: FineRecipe,
) -> Result<Manifest, GenError> {
    let plan = match recipe.formation() {
        None => fine_source::admit(config, limits.source)?,
        Some(formation) => {
            let plan = fine_source::admit(config, limits.source.file_only())?;
            // Admit the recipe actually formed: recipe 7 holds a runoff
            // weight per node that recipe 6 does not (review 3.1-6).
            formation::plan_recipe(
                plan.fine_width,
                plan.fine_height,
                limits.source.max_ram_bytes,
                formation,
            )?;
            plan
        }
    };
    let source_bytes = u64::try_from(plan.file_bytes).map_err(|_| GenError::ResourceEnvelope {
        resource: "staged fine file",
        required: plan.file_bytes,
        limit: u128::from(u64::MAX),
    })?;
    // Peak staging is raw+valley during formation, then retained valley+
    // copied world terrain during the solve. Conservatively retain both file
    // charges alongside all admitted world scratch in either phase.
    let staged_peak = u128::from(source_bytes) * 2;
    let scratch = limits.world.combined_scratch_bytes;
    let mut world_limits = limits.world;
    world_limits.combined_scratch_bytes = u64::try_from(staged_peak)
        .ok()
        .and_then(|staged| scratch.checked_sub(staged))
        .ok_or(GenError::ResourceEnvelope {
            resource: "fine source staging and world copy",
            required: staged_peak,
            limit: u128::from(scratch),
        })?;
    let fine_admission = fine_world::admit_bytes(source_bytes, config, world_limits)?;
    let world_admission = generation_limits::admit(
        config,
        &WorldOutput::scratch_path(out),
        fine_admission.remaining,
    )?;
    let preparation_bytes = world_admission.reservations.continent_preparation_bytes;
    refuse_occupied(out)?;

    let stage = SourceStage::create(out)?;
    let path = stage.source();
    let mut last_check = String::new();
    for attempt in 0..CONTINENT_ATTEMPTS {
        let water = match recipe.formation() {
            Some(formation) => {
                let grid = generate_continent_attempt_formed(seed, config, attempt);
                fine_formation::generate(
                    seed,
                    attempt,
                    config,
                    &grid,
                    &path,
                    limits.source,
                    formation,
                )?
            }
            None => {
                let grid = generate_continent_attempt_fine(seed, config, attempt);
                fine_source::generate(seed, attempt, config, &grid, &path, limits.source)?;
                drop(grid);
                carve_valleys(&stage, seed, config, preparation_bytes)?;
                None
            }
        };
        let mut reader = fine_input::open(&path)?;
        let candidate = fine_input::continent(&mut reader, config, preparation_bytes)?;
        drop(reader);
        let gates = preflight(&candidate, config, recipe);
        // The candidate must not overlap the admitted world-generation peak.
        drop(candidate);
        match gates {
            Ok(()) => {
                let descriptor = FineTerrainDescriptor {
                    recipe_version: recipe.version(),
                    attempt,
                };
                let manifest = generate_world_from_formed_terrain(
                    seed,
                    descriptor,
                    config,
                    &path,
                    out,
                    world_limits,
                    water.as_ref(),
                )?;
                stage.remove()?;
                return Ok(manifest);
            }
            Err(check) => last_check = check,
        }
        fs::remove_file(&path).map_err(|source| write_error(&path, source))?;
    }
    stage.remove()?;
    Err(GenError::Validation {
        check: format!("{last_check} after {CONTINENT_ATTEMPTS} fine-source candidate(s)"),
    })
}

/// Replaces the staged spectral source by its valley-carved field, the
/// recipe-4 authority, before any climate, routing or published height.
fn carve_valleys(
    stage: &SourceStage,
    seed: u64,
    config: GenerateConfig,
    preparation_bytes: u64,
) -> Result<(), GenError> {
    let (path, carved) = (stage.source(), stage.valleys());
    let mut reader = fine_input::open(&path)?;
    let initial = fine_input::continent(&mut reader, config, preparation_bytes)?;
    drop(reader);
    let drainage = hydrology(&initial, &climate(&initial, config.latitude_band()));
    fine_valleys::carve(&path, &carved, &initial, &drainage, seed)?;
    fs::remove_file(&path).map_err(|source| write_error(&path, source))?;
    fs::rename(&carved, &path).map_err(|source| write_error(&carved, source))
}

/// Checks the step-9 gates on one candidate, naming the one that fails.
fn preflight(
    candidate: &ContinentGrid,
    config: GenerateConfig,
    recipe: FineRecipe,
) -> Result<(), String> {
    land_gate(candidate)?;
    let climate = match recipe {
        FineRecipe::Valleys => climate(candidate, config.latitude_band()),
        _ => climate_smoothed_rain(candidate, config.latitude_band()),
    };
    river_gate(&extract_rivers(candidate, &hydrology(candidate, &climate)))
}

#[cfg(test)]
mod tests;
