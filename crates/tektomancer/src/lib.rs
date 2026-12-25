//! The public facade for tektomancer. Consumers depend on this crate only.
//!
//! Mirrors `mockup/04`'s transcript: `World` (manifest) to `Area` (cells and
//! objects) to `Cell` / `Block`.

// `code-prefs.md` §Q1 bans unwrap/expect *outside* `#[cfg(test)]`.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

use std::path::{Path, PathBuf};

pub use tektomancer_core::{
    AreaCells, AreaObjects, Cell, Cover, GenerateConfig, Island, IslandCause, Lake, LatitudeBand,
    LoadError, Manifest, RiverSegment, RoadClass, ShoreClass, ShoreLayer, SizeKm, TerrainKind,
    ValidationStats, FINE_TERRAIN_LATEST_RECIPE_VERSION, FINE_TERRAIN_RECIPE_VERSION,
};
pub use tektomancer_gen::orchestrator::{FineDeliveryLimits, FineRecipe};
pub use tektomancer_gen::{GenError, HydrologyLimits};
pub use tektomancer_render::{AreaImageScale, ImageQuality};
mod atlas;
mod export_quality;
pub use export_quality::{
    export_area_with_overlay, export_area_with_quality, export_area_with_quality_and_style,
    export_overview_with_look, export_overview_with_overlay, export_overview_with_quality,
    export_overview_with_quality_and_style, OverviewLook,
};
pub use tektomancer_render::BandOverlay;
mod world;
pub use atlas::area_atlas_terrain;
pub use world::{Area, World};

/// Cartographic presentation applied to PNG exports.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum MapStyle {
    /// Existing categorical cartography.
    #[default]
    Classic,
    /// Natural atlas terrain color and deterministic relief.
    Atlas,
}

/// Runs the batch, writing a world directory (`mockup/01`).
///
/// # Errors
/// See [`GenError`].
pub fn generate(seed: u64, config: GenerateConfig, out: &Path) -> Result<Manifest, GenError> {
    tektomancer_gen::generate_world(seed, config, out)
}

/// Runs offline world generation with explicit resource limits.
/// Limits admit or reject work without changing the generated physical state.
///
/// # Errors
/// See [`GenError`]. Insufficient admission leaves the output path untouched.
pub fn generate_with_limits(
    seed: u64,
    config: GenerateConfig,
    out: &Path,
    limits: HydrologyLimits,
) -> Result<Manifest, GenError> {
    tektomancer_gen::generate_world_with_limits(seed, config, out, limits)
}

/// Generates a complete world from the first validated canonical fine
/// source of the default recipe ([`tektomancer_core::FINE_TERRAIN_RECIPE_VERSION`])
/// in the fixed deterministic attempt ladder. Legacy generation remains
/// available through [`generate`].
///
/// # Errors
/// Returns source/world admission, generation, validation, or publication errors.
pub fn generate_from_fine_source(
    seed: u64,
    config: GenerateConfig,
    out: &Path,
    limits: FineDeliveryLimits,
) -> Result<Manifest, GenError> {
    tektomancer_gen::orchestrator::generate_world_with_fine_source(seed, config, out, limits)
}

/// [`generate_from_fine_source`] with an explicit fine-terrain recipe:
/// 4 (spectral valleys), 5 (v0.1 formation, replayed exactly), 6, 7, 8 or 9
/// (logic/02 §fine-formation recipes). The manifest records it, and loading
/// and rendering follow it.
///
/// # Errors
/// [`GenError::Validation`] for a recipe this build cannot generate, else
/// as [`generate_from_fine_source`].
pub fn generate_from_fine_recipe(
    seed: u64,
    config: GenerateConfig,
    out: &Path,
    limits: FineDeliveryLimits,
    recipe_version: u16,
) -> Result<Manifest, GenError> {
    let recipe = FineRecipe::from_version(recipe_version).ok_or_else(|| GenError::Validation {
        check: format!("unsupported fine terrain recipe {recipe_version} (expected 4 to 9)"),
    })?;
    tektomancer_gen::orchestrator::generate_world_with_fine_recipe(
        seed, config, out, limits, recipe,
    )
}

/// Output format for `export` (`mockup/03`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    /// Cartographic PNG.
    Png,
    /// Versioned JSON.
    Json,
}

/// An export failure at the facade boundary.
#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    /// The world could not supply the requested tile.
    #[error(transparent)]
    Load(#[from] LoadError),
    /// The renderer refused.
    #[error(transparent)]
    Render(#[from] tektomancer_render::RenderError),
    /// Detailed raster scale is meaningful only for area PNGs.
    #[error("detailed image scale is valid only for area PNG exports")]
    InvalidImageScale,
    /// The artifact could not be written.
    #[error("failed writing {path}: {source}")]
    Write {
        /// The file being written.
        path: String,
        /// Underlying cause.
        #[source]
        source: std::io::Error,
    },
}

/// Exports one area tile to `out`, returning the file written.
///
/// # Errors
/// See [`ExportError`].
pub fn export_area(
    world: &World,
    ax: i32,
    ay: i32,
    out: &Path,
    format: ExportFormat,
) -> Result<PathBuf, ExportError> {
    export_area_with_scale(world, ax, ay, out, format, AreaImageScale::Preview)
}

/// Exports an area at an explicit image scale without retaining it in memory.
///
/// # Errors
/// Detailed scale with JSON is refused. Other failures propagate through
/// [`ExportError`], including stored-layer and physical geometry errors.
pub fn export_area_with_scale(
    world: &World,
    ax: i32,
    ay: i32,
    out: &Path,
    format: ExportFormat,
    scale: AreaImageScale,
) -> Result<PathBuf, ExportError> {
    if format == ExportFormat::Json && scale != AreaImageScale::Preview {
        return Err(ExportError::InvalidImageScale);
    }
    let area = world.read_area(ax, ay)?;
    let origin = area_origin(ax, ay)?;
    let name = format!("area_{ax:02}_{ay:02}");
    let (path, bytes) = match format {
        ExportFormat::Png => (
            out.join(if scale == AreaImageScale::Detail {
                format!("{name}_detail.png")
            } else {
                format!("{name}.png")
            }),
            tektomancer_render::render_area_png(area.cells(), area.objects(), origin, scale)?,
        ),
        ExportFormat::Json => (
            out.join(format!("{name}.json")),
            tektomancer_render::area_json(world.manifest(), ax, ay, area.cells(), area.objects())?
                .into_bytes(),
        ),
    };
    write_export(path, &bytes)
}

/// The global cell at the north-west corner of area `(ax, ay)`.
pub(crate) fn area_origin(
    ax: i32,
    ay: i32,
) -> Result<tektomancer_core::GlobalCell, tektomancer_render::RenderError> {
    let coordinate = |v| {
        u32::try_from(v).map_err(|_| tektomancer_render::RenderError::ChannelGeometry {
            reason: "area origin has a negative global coordinate",
        })
    };
    Ok(tektomancer_core::GlobalCell {
        x: coordinate(ax)? * 512,
        y: coordinate(ay)? * 512,
    })
}

fn write_export(path: PathBuf, bytes: &[u8]) -> Result<PathBuf, ExportError> {
    std::fs::write(&path, bytes).map_err(|e| ExportError::Write {
        path: path.display().to_string(),
        source: e,
    })?;
    Ok(path)
}

/// Renders every loaded area into one overview image at `<out>/overview.png`.
///
/// # Errors
/// Propagates render and write failures.
pub fn export_overview(world: &World, out: &Path, px: u32) -> Result<PathBuf, ExportError> {
    let mut raster = tektomancer_render::OverviewRaster::new(
        world.manifest().areas_wide,
        world.manifest().areas_high,
        px,
    )?;
    for (x, y) in world.area_coords() {
        let area = world.read_area(x, y)?;
        raster.push(tektomancer_core::AreaCoord::new(x, y), area.cells())?;
    }
    write_export(out.join("overview.png"), &raster.finish()?)
}
