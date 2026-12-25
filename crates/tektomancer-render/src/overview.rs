//! Incremental overview rendering from one saved area at a time.

use crate::carto::{river_band, RiverBand, OVERVIEW_SEA};
use crate::RenderError;
use tektomancer_core::{AreaCells, AreaCoord};

mod channel_overlay;
mod oblique;
mod oblique_rows;
mod rivers;
mod sampling;
mod streaming;
pub(crate) use channel_overlay::formed_river_colour;
pub use channel_overlay::OverviewChannelContext;
pub use oblique::{ObliqueRelief, ObliqueReliefBuilder, DEFAULT_TILT_Q12};
use rivers::{atlas_river_colour, widen_trunks};
use sampling::sample_pixel;

pub use streaming::{
    write_atlas_overview_png_with_channels_oblique, write_atlas_overview_png_with_channels_overlay,
    write_overview_png_with_overlay, AtlasChannelLook,
};

#[derive(Clone, Copy)]
enum ChannelStyle {
    Legacy,
    Fine,
    /// Recipe 5 (logic/04 §atlas-formed rivers).
    Formed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Feature {
    Sea,
    Land,
    River(RiverBand),
    Lake,
}

/// Overview-sized buffer that never retains an area's cell grid.
pub struct OverviewRaster {
    width: u32,
    height: u32,
    areas_wide: i32,
    areas_high: i32,
    rgb: Vec<u8>,
    features: Vec<Feature>,
    supplied: Vec<bool>,
}

impl OverviewRaster {
    /// Allocates the final raster; at most 64 million pixels are supported.
    ///
    /// # Errors
    /// Returns a typed error for invalid dimensions or the pixel budget.
    pub fn new(areas_wide: i32, areas_high: i32, px: u32) -> Result<Self, RenderError> {
        let invalid = || RenderError::OverviewDimensions;
        if !(1..=78).contains(&areas_wide)
            || !(1..=78).contains(&areas_high)
            || !(1..=512).contains(&px)
        {
            return Err(invalid());
        }
        let width = u32::try_from(areas_wide).map_err(|_| invalid())? * px;
        let height = u32::try_from(areas_high).map_err(|_| invalid())? * px;
        let pixels = u64::from(width) * u64::from(height);
        if pixels > 64_000_000 {
            return Err(invalid());
        }
        Self::allocate(areas_wide, areas_high, width, height)
    }

    fn allocate(
        areas_wide: i32,
        areas_high: i32,
        width: u32,
        height: u32,
    ) -> Result<Self, RenderError> {
        let pixels = usize::try_from(u64::from(width) * u64::from(height))
            .map_err(|_| RenderError::ExactOverviewDimensions)?;
        let mut rgb = vec![0; pixels * 3];
        for pixel in rgb.as_chunks_mut::<3>().0 {
            pixel.copy_from_slice(&OVERVIEW_SEA);
        }
        Ok(Self {
            width,
            height,
            areas_wide,
            areas_high,
            rgb,
            features: vec![Feature::Sea; pixels],
            supplied: vec![
                false;
                usize::try_from(areas_wide * areas_high)
                    .map_err(|_| RenderError::OverviewDimensions)?
            ],
        })
    }

    /// Incorporates one area; input order cannot affect the image.
    ///
    /// # Errors
    /// Refuses out-of-range or duplicate areas.
    pub fn push(&mut self, at: AreaCoord, cells: &AreaCells) -> Result<(), RenderError> {
        if at.x < 0 || at.y < 0 || at.x >= self.areas_wide || at.y >= self.areas_high {
            return Err(RenderError::OverviewDimensions);
        }
        let offset = usize::try_from(at.y * self.areas_wide + at.x)
            .map_err(|_| RenderError::OverviewDimensions)?;
        if self.supplied[offset] {
            return Err(RenderError::DuplicateOverviewArea { area: at });
        }
        let ox = u32::try_from(at.x).map_err(|_| RenderError::OverviewDimensions)?;
        let oy = u32::try_from(at.y).map_err(|_| RenderError::OverviewDimensions)?;
        let areas_wide =
            u32::try_from(self.areas_wide).map_err(|_| RenderError::OverviewDimensions)?;
        let areas_high =
            u32::try_from(self.areas_high).map_err(|_| RenderError::OverviewDimensions)?;
        let width = self.width;
        let output_x0 = ox * width / areas_wide;
        let output_x1 = (ox + 1) * width / areas_wide;
        let output_y0 = oy * self.height / areas_high;
        let output_y1 = (oy + 1) * self.height / areas_high;
        let tile_width = output_x1 - output_x0;
        let tile_height = output_y1 - output_y0;
        for py in 0..tile_height {
            for pxi in 0..tile_width {
                let (colour, best) =
                    sample_pixel(cells, None, (tile_width, tile_height), (pxi, py))?;

                let x = output_x0 + pxi;
                let y = output_y0 + py;
                let Ok(pixel) = usize::try_from(y * width + x) else {
                    continue;
                };
                self.rgb[pixel * 3..pixel * 3 + 3].copy_from_slice(&colour);
                self.features[pixel] = best;
            }
        }
        self.supplied[offset] = true;
        Ok(())
    }

    /// Applies final river styling and encodes the overview.
    ///
    /// Areas not supplied remain ocean; stored-world exports supply every area
    /// and propagate missing-layer errors before calling this method.
    ///
    /// # Errors
    /// Returns the PNG encoding error.
    pub fn finish(mut self) -> Result<Vec<u8>, RenderError> {
        let row_width =
            usize::try_from(self.width).map_err(|_| RenderError::ExactOverviewDimensions)?;
        widen_trunks(row_width, 0, &self.features, &mut self.rgb);
        crate::encode_png(self.width, self.height, &self.rgb)
    }
}

fn validate_exact_dimensions(
    areas_wide: i32,
    areas_high: i32,
    width: u32,
    height: u32,
) -> Result<(), RenderError> {
    if !(1..=78).contains(&areas_wide)
        || !(1..=78).contains(&areas_high)
        || !(1..=32_768).contains(&width)
        || !(1..=32_768).contains(&height)
        || i64::from(width) < i64::from(areas_wide)
        || i64::from(height) < i64::from(areas_high)
    {
        return Err(RenderError::ExactOverviewDimensions);
    }
    Ok(())
}
