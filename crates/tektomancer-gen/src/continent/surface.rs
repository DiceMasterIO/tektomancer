//! The continent's 1 km surface sampled on the world's 100 m cells.
//!
//! Every sample is a pure function of the coarse grid, the seed and an
//! absolute cell — never of any area's fine output — so neighbouring areas
//! agree by construction and may generate in any order (`logic/01`
//! invariant).

use super::ContinentGrid;
use tektomancer_core::{AreaCoord, AREA_CELLS};

/// Absolute cell coordinates of a tile-local offset.
///
/// `local` may equal [`AREA_CELLS`], which addresses the neighbour's first
/// cell — that is how a shared edge is named identically by both tiles.
#[must_use]
pub fn abs_cell(area: AreaCoord, local_x: u16, local_y: u16) -> (i32, i32) {
    (
        area.x * i32::from(AREA_CELLS) + i32::from(local_x),
        area.y * i32::from(AREA_CELLS) + i32::from(local_y),
    )
}

/// Initial terrain elevation at an absolute cell, in millimetres, sampled
/// directly: shared preparation gets the same heights from cached rows
/// (`area::prepare`), then evolves the whole modeled rectangle.
#[cfg(test)]
pub fn boundary_height(seed: u64, continent: &ContinentGrid, abs_x: i32, abs_y: i32) -> i32 {
    let coarse = coarse_height(continent, abs_x, abs_y);
    let relief = refinement_relief(coarse, |dx, dy| {
        coarse_height(
            continent,
            abs_x.saturating_add(dx),
            abs_y.saturating_add(dy),
        )
    });
    let refined = refine_height(seed, coarse, relief, abs_x, abs_y);
    super::structural_relief::sample_height(seed, abs_x, abs_y, refined, coarse, |x, y| {
        coarse_height(continent, x, y)
    })
}

/// Regional detail correction (`logic/02`): the largest regional height
/// change to a neighbor 1 km away. Sampling the same continuous surface at
/// translated absolute coordinates avoids a new envelope jump at grid cuts.
/// The full i32 height difference fits i64, including opposite extremes.
pub(crate) fn refinement_relief(
    coarse: i32,
    mut sample_offset: impl FnMut(i32, i32) -> i32,
) -> i64 {
    const OFFSETS: [(i32, i32); 8] = [
        (0, -10),
        (10, -10),
        (10, 0),
        (10, 10),
        (0, 10),
        (-10, 10),
        (-10, 0),
        (-10, -10),
    ];
    OFFSETS
        .into_iter()
        .map(|(dx, dy)| (i64::from(sample_offset(dx, dy)) - i64::from(coarse)).abs())
        .max()
        .unwrap_or(0)
}

/// Add bounded area detail to an already sampled regional elevation.
pub(crate) fn refine_height(seed: u64, coarse: i32, relief: i64, abs_x: i32, abs_y: i32) -> i32 {
    // Regional detail correction (`logic/02`): local relief sets roughness.
    // Raising the same regional surface above sea level must not amplify
    // its detail into closed depressions. Preserve the existing absolute
    // amplitude cap and the regional land/sea sign below (§Q8).
    let amplitude = if coarse > 0 {
        relief.clamp(0, 90_000)
    } else {
        1_500
    };
    let detail = i64::from(super::area_detail::sample(seed ^ 0x00A1_2EA5, abs_x, abs_y));

    #[allow(clippy::cast_possible_truncation)]
    {
        let detailed = i64::from(coarse) + ((detail * amplitude) >> 15);
        let bounded = if coarse > 0 {
            detailed.max(1)
        } else {
            detailed.min(0)
        };
        bounded.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    }
}

/// The bounded affine-preserving regional surface sampled from the 1 km
/// continent grid, with no area-scale detail added.
///
/// This is the uplift pattern. The artifact raises land "fastest near the
/// mountain edge, slowly in the lowland" — a regional trend. Driving uplift
/// from the noise-refined relief instead amplifies every per-cell bump for
/// the whole run, and the bumps grow into dams that close off basins.
#[must_use]
pub fn coarse_height(continent: &ContinentGrid, abs_x: i32, abs_y: i32) -> i32 {
    crate::terrain_interpolation::sample(abs_x, abs_y, |x, y| continent.get(x, y).raw())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abs_cell_maps_tiles_without_overlap() {
        let got = [(0, 0, 0), (0, 0, 511), (1, 0, 0), (1, 3, 0)]
            .map(|(x, y, local)| abs_cell(AreaCoord::new(x, y), local, local));
        assert_eq!(got, [(0, 0), (511, 511), (512, 0), (512, 1536)]);
    }
}
