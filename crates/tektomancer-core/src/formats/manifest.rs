//! `world.json` — the manifest and completion stamp (`mockup/02`).
//!
//! Written last by the batch: its absence is what makes a partial world
//! unloadable (`04-data-flow.md`).

use super::shore::SHORE_PATH;
use super::FORMAT_VERSION;
use crate::config::GenerateConfig;
use crate::error::LoadError;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Plausibility statistics printed by `generate` and stored for `load`
/// (`logic/01` step 9, `mockup/01` validation footer).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationStats {
    /// Land cells per thousand continent cells.
    pub land_fraction_permille: u16,
    /// Area tiles written.
    pub area_count: u32,
    /// Settlements placed across the continent.
    pub settlement_count: u32,
    /// Named rivers reaching the sea.
    pub named_river_count: u32,
    /// Continent river objects (unnamed until step 8).
    #[serde(default)]
    pub river_count: u32,
}

/// Identity of an optional canonical fine terrain layer.
///
/// Its path is fixed by [`FINE_TERRAIN_PATH`], so a manifest cannot redirect
/// the loader to an arbitrary file. The world seed is already in [`Manifest`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FineTerrainDescriptor {
    /// Version of the source recipe that generated the layer.
    pub recipe_version: u16,
    /// Deterministic continent/source validation attempt.
    pub attempt: u8,
}

/// The only relative path for a persisted canonical fine terrain layer.
pub const FINE_TERRAIN_PATH: &str = "terrain/fine.bin";
/// Highest fine-terrain recipe understood by this build. Recipe 2 is the
/// delivered baseline, recipe 3 is the fine-specific raw macro/spectral
/// source, recipe 4 is that source after canonical valley formation, and
/// recipe 5 is multi-resolution stream-power formation from the macro surface
/// as v0.1 shipped it, and recipe 6 (v0.2) adds tectonic margins, belt
/// relief, maturity, roughness, coast stages and stored water forms, and
/// recipe 7 (v0.4) adds climate: runoff-weighted channels and arid
/// endorheic basins with terminal lakes and playas (`logic/02`
/// §fine-formation recipes). Every older recipe still loads and renders as
/// it did.
///
/// This is the recipe new worlds use by default: recipe 9 (recipe 7 plus
/// the 2026-10 review corrections). `--recipe 7` reproduces v0.4–v0.8
/// default worlds exactly, `--recipe 6` v0.2–v0.3 worlds.
pub const FINE_TERRAIN_RECIPE_VERSION: u16 = 9;

/// The newest fine-terrain recipe this build generates and reads (recipe 9:
/// recipe 7 plus the 2026-10 review corrections). Manifests may name any
/// recipe from 1 to this one.
pub const FINE_TERRAIN_LATEST_RECIPE_VERSION: u16 = 9;

/// Everything needed to identify, verify, or regenerate a world.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// World-format major (`logic/05` version gate).
    pub format_version: u32,
    /// The build that wrote this world, under the project's former name.
    pub arda_version: String,
    /// The sole source of nondeterminism (`mockup/01` `--seed`).
    pub seed: u64,
    /// Config echo — enough to regenerate.
    pub config: GenerateConfig,
    /// Area tiles across.
    pub areas_wide: i32,
    /// Area tiles down.
    pub areas_high: i32,
    /// Validation statistics.
    pub stats: ValidationStats,
    /// Present only for worlds that published a canonical fine terrain layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fine_terrain: Option<FineTerrainDescriptor>,
}

impl Manifest {
    /// Where the world lies for the climate-to-biome rules: its latitude
    /// band over its 100 m cell rows, with the seasonal shift of the tree and
    /// snow lines on for recipe-9 fine worlds (`crate::biome`).
    #[must_use]
    pub fn biome_frame(&self) -> crate::biome::Frame {
        let band = self.config.latitude_band();
        let rows = self.config.size_km().height.saturating_mul(10);
        let seasonal = self
            .fine_terrain
            .is_some_and(|fine| fine.recipe_version >= 9);
        crate::biome::Frame::new(band.south_deg, band.north_deg, rows).with_seasons(seasonal)
    }
}

/// Manifest file name inside a world directory.
pub const MANIFEST_NAME: &str = "world.json";

/// Writes `world.json` into `dir`.
///
/// Serialises a struct with a fixed field order, so repeated writes of equal
/// manifests are byte-identical (`logic/04`).
///
/// # Errors
/// Returns [`LoadError::ManifestUnreadable`] when the directory cannot be
/// written.
pub fn write_manifest(dir: &Path, manifest: &Manifest) -> Result<(), LoadError> {
    let bytes = serde_json::to_vec_pretty(manifest).map_err(|e| unreadable(dir, &e))?;
    std::fs::write(dir.join(MANIFEST_NAME), bytes).map_err(|e| unreadable(dir, &e))
}

/// The manifest of `dir` could not be read or written, for `reason`.
fn unreadable(dir: &Path, reason: &dyn std::error::Error) -> LoadError {
    LoadError::ManifestUnreadable {
        dir: dir.display().to_string(),
        reason: reason.to_string(),
    }
}

/// Reads and version-gates `world.json` from `dir`.
///
/// # Errors
/// - [`LoadError::ManifestMissing`] when the file is absent (partial world).
/// - [`LoadError::ManifestUnreadable`] when it will not parse.
/// - [`LoadError::VersionSkew`] when the format major does not exactly match
///   this build's.
pub fn read_manifest(dir: &Path) -> Result<Manifest, LoadError> {
    let path = dir.join(MANIFEST_NAME);
    let bytes = std::fs::read(&path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => LoadError::ManifestMissing {
            dir: dir.display().to_string(),
        },
        _ => unreadable(dir, &e),
    })?;
    let manifest: Manifest = serde_json::from_slice(&bytes).map_err(|e| unreadable(dir, &e))?;

    // Exact major match: older and newer worlds are both refused with
    // the regenerate remedy (feature 02 §Q6, `logic/05`).
    if manifest.format_version != FORMAT_VERSION {
        return Err(LoadError::VersionSkew {
            found: manifest.format_version,
            supported: FORMAT_VERSION,
        });
    }
    Ok(effective_recipe(dir, manifest))
}

/// The recipe a world's terrain was actually formed by.
///
/// v0.2.0 formed its fine terrain with what is now recipe 6 but recorded
/// `recipe_version: 5`; only recipe 6 writes [`SHORE_PATH`]. A recipe-5
/// manifest beside a shore layer is therefore read as recipe 6, so
/// rendering and everything else recipe-dependent treat the terrain as it
/// was formed (`logic/02` §fine-formation recipes). The file on disk is
/// left as written.
fn effective_recipe(dir: &Path, mut manifest: Manifest) -> Manifest {
    if let Some(fine) = manifest.fine_terrain.as_mut() {
        if fine.recipe_version == 5 && dir.join(SHORE_PATH).is_file() {
            fine.recipe_version = 6;
        }
    }
    manifest
}
