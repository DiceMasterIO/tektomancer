//! Per-pixel overview sampling of one saved area: feature ownership over the
//! pixel's cell footprint and the Atlas ground beneath saved channels.

use super::Feature;
use crate::atlas::{axis_kernel, AxisKernel};
use crate::carto::{
    land_colour, river_band, river_band_colour, LAKE_FILL, LAKE_MIN_BLOCK_DEN, OVERVIEW_SEA,
};
use crate::{AtlasTerrain, RenderError};
use tektomancer_core::{AreaCells, CellCoord, TerrainKind, AREA_CELLS};

/// One pixel and the feature that owns it. In an Atlas overview the saved
/// channel geometry draws the rivers, so a river pixel shows its ground.
pub(super) fn sample_pixel(
    cells: &AreaCells,
    terrain: Option<&AtlasTerrain>,
    (tile_width, tile_height): (u32, u32),
    (x, y): (u32, u32),
) -> Result<([u8; 3], Feature), RenderError> {
    // Half-open bounds retain the rightmost/bottom cells even when 512 is
    // not divisible by the output tile size. These bounds own feature masks.
    let side = u32::from(AREA_CELLS);
    let x0 = x * side / tile_width;
    let x1 = ((x + 1) * side / tile_width).max(x0 + 1);
    let y0 = y * side / tile_height;
    let y1 = ((y + 1) * side / tile_height).max(y0 + 1);
    // Lake coverage, rather than feature precedence, determines lake fill.
    let mut best = Feature::Sea;
    let mut height_sum: i64 = 0;
    let mut land_count: i64 = 0;
    let mut lake_cells: u32 = 0;
    let mut block_cells: u32 = 0;
    for sy in y0..y1 {
        for sx in x0..x1 {
            let (Ok(sxu), Ok(syu)) = (u16::try_from(sx), u16::try_from(sy)) else {
                continue;
            };
            let Some(at) = CellCoord::new(sxu, syu) else {
                continue;
            };
            let cell = cells.get(at);
            block_cells += 1;
            match cell.terrain {
                TerrainKind::Lake => lake_cells += 1,
                TerrainKind::Sea => {}
                TerrainKind::Land => {
                    height_sum += i64::from(cell.height.raw());
                    land_count += 1;
                    best = best.max(match river_band(cell.discharge.raw()) {
                        Some(band) => Feature::River(band),
                        None => Feature::Land,
                    });
                }
            }
        }
    }
    if lake_cells * LAKE_MIN_BLOCK_DEN >= block_cells {
        best = Feature::Lake;
    }
    let Some(terrain) = terrain else {
        // Include channel cells in the land mean to preserve the ground tint.
        let mean = height_sum / land_count.max(1);
        let colour = match best {
            Feature::Sea => OVERVIEW_SEA,
            Feature::Land => land_colour(i32::try_from(mean).unwrap_or(0)),
            Feature::River(band) => river_band_colour(band),
            Feature::Lake => LAKE_FILL,
        };
        return Ok((colour, best));
    };
    let (x_kernel, y_kernel) = (axis_kernel(x, tile_width)?, axis_kernel(y, tile_height)?);
    let linear = |kernel| matches!(kernel, AxisKernel::Linear { .. });
    let class = match best {
        Feature::Lake => TerrainKind::Lake,
        _ if linear(x_kernel) && linear(y_kernel) => {
            let owner = CellCoord::new(
                u16::try_from(x0).map_err(|_| RenderError::ExactOverviewDimensions)?,
                u16::try_from(y0).map_err(|_| RenderError::ExactOverviewDimensions)?,
            )
            .ok_or(RenderError::ExactOverviewDimensions)?;
            terrain.contour_class(x_kernel, y_kernel, owner, cells.get(owner).terrain)?
        }
        Feature::Sea => TerrainKind::Sea,
        Feature::Land | Feature::River(_) => TerrainKind::Land,
    };
    let feature = match class {
        TerrainKind::Sea => Feature::Sea,
        TerrainKind::Land => Feature::Land,
        TerrainKind::Lake => Feature::Lake,
    };
    if class == TerrainKind::Lake && !terrain.has_lake_depths() {
        return Ok((LAKE_FILL, feature));
    }
    Ok((terrain.sample(x_kernel, y_kernel, class)?, feature))
}
