//! The overlay hook: painting on rows the exporters have finished.
//!
//! Overview and area exporters stream finished RGB rows to the PNG encoder.
//! A [`BandOverlay`] sees each group of rows once, just before encoding, and
//! may paint on it. The renderer knows nothing of what is painted (the
//! society layer lives in crates above this one), and `None` is exactly the
//! path without overlay: same pixels, same bytes.

use crate::RenderError;

/// A painter of finished pixel rows.
///
/// Rows arrive in increasing `y0` order, each group exactly once. The slice
/// holds `rows.len() / (3 * width)` whole rows of tightly packed RGB. An
/// overlay must paint pixels as a pure function of their position in the
/// full image, so any grouping of rows gives the same image; a symbol
/// that straddles two groups paints its share in each.
pub trait BandOverlay: Sync {
    /// Paints rows `y0 ..` of an image `width` pixels across.
    ///
    /// # Errors
    /// An overlay-specific failure, usually [`RenderError::Overlay`].
    fn paint(&self, y0: u32, rows: &mut [u8], width: u32) -> Result<(), RenderError>;

    /// Rows per [`Self::paint`] call the area exporter should hand over for
    /// an image `width` pixels across (overviews always use 256-row bands).
    /// The group is held in memory, so keep `rows * width` bounded.
    fn area_rows(&self, _width: u32) -> usize {
        AREA_OVERLAY_ROWS
    }
}

/// Default rows per group the area exporter hands to an overlay.
pub const AREA_OVERLAY_ROWS: usize = 64;
