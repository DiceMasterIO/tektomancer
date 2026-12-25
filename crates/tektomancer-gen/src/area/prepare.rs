//! Freeze one evolved physical domain, then slice its immutable prepared areas.
use crate::continent::{
    structural_relief,
    surface::{abs_cell, coarse_height, refine_height, refinement_relief},
    Continent,
};
use crate::hydrology::{
    prepared_domain::PreparedDomain, HydrologyError, PreparedExtent, PreparedTerrain,
};
use tektomancer_core::{AreaCoord, HeightMm, RainfallMm, AREA_CELLS};

/// Physical heights shared by publication areas and modeled fringe cells.
pub(crate) struct SharedTerrain {
    width: usize,
    height: usize,
    heights: Vec<i32>,
}

impl SharedTerrain {
    /// Adopt an already finalized physical bed without synthesizing or evolving it.
    pub(crate) fn from_heights(
        domain: PreparedDomain,
        heights: Vec<i32>,
    ) -> Result<Self, HydrologyError> {
        let width = domain.width() as usize;
        let height = domain.height() as usize;
        if heights.len() != width * height {
            return Err(HydrologyError::TerrainPreparation(
                "final bed shape mismatch",
            ));
        }
        Ok(Self {
            width,
            height,
            heights,
        })
    }

    /// Logic/02 "Shared terrain correction": area coordinates partition output,
    /// never the physical boundary conditions or upstream catchment.
    pub(crate) fn build(
        seed: u64,
        continent: &Continent,
        domain: PreparedDomain,
    ) -> Result<Self, HydrologyError> {
        let width = domain.width() as usize;
        let height = domain.height() as usize;
        super::evolution::scratch_bytes(width, height)?;
        super::temperature::sample_temperature_base(&continent.grid, &continent.climate, 0, 0)?;
        let count = width * height;
        let mut heights = Vec::new();
        let mut uplift = Vec::new();
        heights.try_reserve_exact(count).map_err(|_| {
            HydrologyError::TerrainPreparation("physical terrain allocation refused")
        })?;
        uplift.try_reserve_exact(count).map_err(|_| {
            HydrologyError::TerrainPreparation("regional terrain allocation refused")
        })?;
        let side = |cells: u32| {
            i32::try_from(cells)
                .map_err(|_| HydrologyError::TerrainPreparation("terrain coordinate"))
        };
        let (columns, rows) = (side(domain.width())?, side(domain.height())?);
        for y in 0..rows {
            for x in 0..columns {
                uplift.push(coarse_height(&continent.grid, x, y));
            }
        }
        // logic/02 "Regional detail correction": immutable regional relief
        // supplies detail amplitude. Reuse this already-admitted dense field
        // instead of interpolating eight more times for every modeled cell.
        for y in 0..rows {
            for x in 0..columns {
                let at = heights.len();
                let relief = cached_relief(&uplift, width, height, x, y, |nx, ny| {
                    coarse_height(&continent.grid, nx, ny)
                });
                let refined = refine_height(seed, uplift[at], relief, x, y);
                heights.push(cached_structural_height(
                    seed,
                    &uplift,
                    (width, height),
                    x,
                    y,
                    refined,
                    |nx, ny| coarse_height(&continent.grid, nx, ny),
                ));
            }
        }
        super::evolution::evolve(&mut heights, &uplift, width, height)?;
        Ok(Self {
            width,
            height,
            heights,
        })
    }
}

// The dense regional field at an absolute cell. Coordinates and dimensions have
// passed the domain's i32/u32 checks. Outside samples use the public sampler's
// regional surface; clamping to this cache instead would create a different
// physical condition at the modeled rim.
fn regional_at(
    regional: &[i32],
    (width, height): (usize, usize),
    x: i32,
    y: i32,
    outside: impl Fn(i32, i32) -> i32,
) -> i32 {
    match (usize::try_from(x), usize::try_from(y)) {
        (Ok(column), Ok(row)) if column < width && row < height => regional[row * width + column],
        _ => outside(x, y),
    }
}

fn cached_relief(
    regional: &[i32],
    width: usize,
    height: usize,
    x: i32,
    y: i32,
    outside: impl Fn(i32, i32) -> i32,
) -> i64 {
    let at = |x, y| regional_at(regional, (width, height), x, y, &outside);
    refinement_relief(at(x, y), |dx, dy| {
        at(x.saturating_add(dx), y.saturating_add(dy))
    })
}

// The dense unperturbed regional field is already owned for uplift. Interior
// 5 km gate samples reuse it; true outside samples use the same absolute
// sampler as direct boundary_height. There is no tile or crop-edge clamp.
fn cached_structural_height(
    seed: u64,
    regional: &[i32],
    dimensions: (usize, usize),
    x: i32,
    y: i32,
    refined: i32,
    outside: impl Fn(i32, i32) -> i32,
) -> i32 {
    let at = |x, y| regional_at(regional, dimensions, x, y, &outside);
    structural_relief::sample_height(seed, x, y, refined, at(x, y), at)
}

/// Copy the modeled cells; padding outside `valid` is never serialized.
///
/// # Errors
/// Returns a terrain preparation error for invalid domain dimensions or inconsistent climate.
pub(crate) fn prepare_area_terrain(
    terrain: &SharedTerrain,
    continent: &Continent,
    area: AreaCoord,
    valid: PreparedExtent,
) -> Result<PreparedTerrain, HydrologyError> {
    if valid.width == 0
        || valid.height == 0
        || valid.width > AREA_CELLS
        || valid.height > AREA_CELLS
    {
        return Err(HydrologyError::TerrainPreparation(
            "invalid prepared extent",
        ));
    }
    let invalid = || HydrologyError::TerrainPreparation("prepared area outside physical domain");
    let (x0, y0) = abs_cell(area, 0, 0);
    let x0 = usize::try_from(x0).map_err(|_| invalid())?;
    let y0 = usize::try_from(y0).map_err(|_| invalid())?;
    if x0
        .checked_add(usize::from(valid.width))
        .is_none_or(|end| end > terrain.width)
        || y0
            .checked_add(usize::from(valid.height))
            .is_none_or(|end| end > terrain.height)
    {
        return Err(invalid());
    }
    // Reject malformed climate before allocating the prepared copy.
    super::temperature::sample_temperature_base(&continent.grid, &continent.climate, 0, 0)?;
    let count = usize::from(AREA_CELLS) * usize::from(AREA_CELLS);
    let mut heights = vec![HeightMm::new(0); count];
    for y in 0..usize::from(valid.height) {
        for x in 0..usize::from(valid.width) {
            heights[y * usize::from(AREA_CELLS) + x] =
                HeightMm::new(terrain.heights[(y0 + y) * terrain.width + x0 + x]);
        }
    }
    let annual_rain = super::area_rainfall(continent, area)
        .into_iter()
        .map(RainfallMm::new)
        .collect();
    let mut temperature_base_centi = Vec::with_capacity(count);
    for y in 0..AREA_CELLS {
        for x in 0..AREA_CELLS {
            let (ax, ay) = abs_cell(area, x, y);
            temperature_base_centi.push(super::temperature::sample_temperature_base(
                &continent.grid,
                &continent.climate,
                ax,
                ay,
            )?);
        }
    }
    Ok(PreparedTerrain {
        area,
        valid,
        heights,
        annual_rain,
        temperature_base_centi,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::continent::build_continent;
    use crate::orchestrator::tests::fixtures::{smallest, world};

    #[test]
    fn an_area_beyond_the_world_is_refused() {
        // Five columns and three rows of the outer areas belong to it.
        let terrain = SharedTerrain {
            width: 1_029,
            height: 515,
            heights: (0..1_029 * 515).collect(),
        };
        let mut continent = build_continent(1, world(64, 64), 0);
        let cut = |continent: &Continent, (x, y), (width, height)| {
            let valid = PreparedExtent {
                width,
                height,
                boundary: crate::hydrology::types::MarineBoundary::default(),
            };
            prepare_area_terrain(&terrain, continent, AreaCoord::new(x, y), valid)
        };
        for (area, fits, large) in [
            ((2, 0), (5, 512), (6, 512)),
            ((0, 1), (512, 3), (512, 4)),
            ((0, 0), (1, 1), (0, 1)),
            ((0, 0), (1, 1), (1, 0)),
            ((0, 0), (512, 1), (513, 1)),
            ((0, 0), (1, 512), (1, 513)),
        ] {
            assert!(cut(&continent, area, fits).is_ok(), "{area:?} {fits:?}");
            assert!(cut(&continent, area, large).is_err(), "{area:?} {large:?}");
        }
        let south = cut(&continent, (1, 1), (512, 3)).unwrap().heights;
        let corners = (south[0].raw(), south[2 * 512 + 511].raw());
        assert_eq!(corners, (512 * 1_029 + 512, 514 * 1_029 + 1_023));
        assert!(cut(&continent, (-1, 0), (1, 1)).is_err());
        assert!(cut(&continent, (0, -1), (1, 1)).is_err());
        continent.climate.ocean.pop();
        assert!(cut(&continent, (0, 0), (1, 1)).is_err());
        assert!(SharedTerrain::from_heights(smallest(), vec![0; 640 * 640 - 1]).is_err());
    }
}
