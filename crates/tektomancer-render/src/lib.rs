//! PNG and JSON export. Reads stored worlds only — never depends on `tektomancer-gen`.

// `code-prefs.md` §Q1 bans unwrap/expect *outside* `#[cfg(test)]`.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod atlas;
mod channel_curve;
mod channel_geometry;
mod channels;
mod hydrology_json;
mod interpolate;
mod overlay;
mod overview;
mod quality;
use tektomancer_core::GlobalCell;

pub mod carto;
pub mod json;

pub use atlas::{
    formed_river_rgb, AtlasFineWorldBounds, AtlasHalo, AtlasNeighbor, AtlasTerrain, ReliefGeometry,
    ReliefSurface, SALT_CRUST, SALT_MUDFLAT, SALT_NONE, SALT_SALINE_LAKE,
};
pub use carto::{render_area_png, render_area_png_to_with_overlay};
pub use channels::AreaImageScale;
pub use json::{area_json, SCHEMA_VERSION};
pub use overlay::{BandOverlay, AREA_OVERLAY_ROWS};
pub use overview::{
    write_atlas_overview_png_with_channels_oblique, write_atlas_overview_png_with_channels_overlay,
    write_overview_png_with_overlay, AtlasChannelLook, ObliqueRelief, ObliqueReliefBuilder,
    OverviewChannelContext, OverviewRaster, DEFAULT_TILT_Q12,
};
pub use quality::ImageQuality;

#[cfg(test)]
mod tests;

use thiserror::Error;

/// An export failure (`logic/04` refusals).
#[derive(Debug, Error)]
pub enum RenderError {
    /// A requested PNG edge length is outside the supported range.
    #[error("PNG quality must be 512–32768 pixels (for example: 512, 8k, 32k)")]
    InvalidImageQuality,
    /// The PNG encoder failed.
    #[error("png encoding failed")]
    Png,
    /// Supplied standing-water surfaces or cell memberships are inconsistent.
    #[error("invalid lake geometry: {reason}")]
    LakeGeometry {
        /// The failed surface, membership, or resource rule.
        reason: &'static str,
    },
    /// Physical geometry, raster work or memory bounds were violated.
    #[error("invalid channel geometry: {reason}")]
    ChannelGeometry {
        /// The failed physical or resource rule.
        reason: &'static str,
    },
    /// Neighbor context or exact resampling invariants were violated.
    #[error("invalid atlas context: {reason}")]
    AtlasContext {
        /// The violated context or sampling rule.
        reason: &'static str,
    },
    /// Overview dimensions exceed supported ranges or the pixel budget.
    #[error(
        "overview requires 1–78 areas per axis, 1–512 pixels per area, and at most 64000000 pixels"
    )]
    OverviewDimensions,
    /// Exact-size overview dimensions exceed axis or pixel limits.
    #[error(
        "exact overview requires 1–78 areas per axis, at least one pixel per area per axis, and 1–32768 pixels per axis; buffered exports additionally allow at most 134217728 pixels"
    )]
    ExactOverviewDimensions,
    /// An overview tile was supplied twice.
    #[error("overview area {area:?} was supplied more than once")]
    DuplicateOverviewArea {
        /// Duplicate area coordinate.
        area: tektomancer_core::AreaCoord,
    },
    /// A JSON value could not be serialized.
    #[error("JSON serialization failed: {reason}")]
    Json {
        /// Serializer failure.
        reason: String,
    },
    /// An overlay could not paint its rows.
    #[error("overlay failed: {reason}")]
    Overlay {
        /// What failed.
        reason: String,
    },
}

/// Encodes an RGB buffer as a PNG.
///
/// Compression and filter are pinned so repeated exports are byte-identical
/// (`logic/04`).
pub(crate) fn encode_png(width: u32, height: u32, rgb: &[u8]) -> Result<Vec<u8>, RenderError> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Default);
        encoder.set_filter(png::FilterType::NoFilter);
        let mut writer = encoder.write_header().map_err(|_| RenderError::Png)?;
        writer.write_image_data(rgb).map_err(|_| RenderError::Png)?;
    }
    Ok(out)
}

/// Encodes rows without retaining the uncompressed image or final PNG.
pub(crate) fn encode_png_rows<W, E>(
    width: u32,
    height: u32,
    output: W,
    write_rows: impl FnOnce(&mut dyn std::io::Write) -> Result<(), E>,
) -> Result<(), E>
where
    W: std::io::Write,
    E: From<RenderError>,
{
    let mut encoder = png::Encoder::new(output, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Default);
    encoder.set_filter(png::FilterType::NoFilter);
    let mut writer = encoder.write_header().map_err(|_| RenderError::Png)?;
    {
        let mut stream = writer
            .stream_writer_with_size(64 * 1024)
            .map_err(|_| RenderError::Png)?;
        write_rows(&mut stream)?;
        stream.finish().map_err(|_| RenderError::Png)?;
    }
    writer.finish().map_err(|_| RenderError::Png)?;
    Ok(())
}
