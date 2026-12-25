//! Continent generation (`logic/01`).
//!
//! Skeleton scope: plates, kinematic-lite tectonics, coast, and the 4 km to
//! 1 km upsample. Climate, hydrology, human geography, and naming arrive at
//! build-order step 4.

mod area_detail;
pub mod aridity;
pub mod climate;
pub mod climate9;
pub mod coast;
pub mod erode;
pub mod hydrology;
pub mod margins;
pub mod plates;
pub(crate) mod structural_relief;
pub mod surface;
pub mod tectonics;

use crate::noise::fbm;
use coast::{
    continental_mask, graded_base_mm, rim_forced_ocean, shelf_gradient, CONTINENTALITY_FULL,
};
use plates::SimExtent;
use tektomancer_core::{GenerateConfig, HeightMm};

/// Simulation cell size in kilometres (`logic/01` step 2).
const SIM_CELL_KM: i32 = 4;
/// Tectonic steps in the skeleton pass; the full stage runs 100.
const SKELETON_STEPS: u16 = 20;
/// Cells of guaranteed ocean at the visible map edge.
const RIM_MARGIN: i32 = 2;

/// The 1 km continent working grid (`logic/01` step 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContinentGrid {
    width: i32,
    height: i32,
    height_mm: Vec<i32>,
}

/// A supplied continent raster cannot be indexed as a positive i32 rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("continent raster requires positive axes, at most i32::MAX cells, and exactly width * height heights")]
pub struct ContinentGridError;

impl ContinentGrid {
    /// Construct the climate/drainage grid from samples of an authoritative surface.
    ///
    /// Heights are row-major millimetres at 1 km spacing. This does not change
    /// heights, force an ocean rim, or run erosion: those belong to the source.
    ///
    /// # Errors
    /// Rejects empty, oversized, or incorrectly sized rasters before indexing.
    pub fn from_heights(
        width: i32,
        height: i32,
        height_mm: Vec<i32>,
    ) -> Result<Self, ContinentGridError> {
        let count = width
            .checked_mul(height)
            .filter(|_| width > 0 && height > 0)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or(ContinentGridError)?;
        if height_mm.len() != count {
            return Err(ContinentGridError);
        }
        Ok(Self {
            width,
            height,
            height_mm,
        })
    }

    /// Grid width in 1 km cells.
    #[must_use]
    pub const fn width(&self) -> i32 {
        self.width
    }

    /// Grid height in 1 km cells.
    #[must_use]
    pub const fn height(&self) -> i32 {
        self.height
    }

    /// Row-major index of a cell; out-of-range coordinates clamp to the edge.
    pub(crate) fn index(&self, x: i32, y: i32) -> usize {
        let cx = x.clamp(0, self.width - 1);
        let cy = y.clamp(0, self.height - 1);
        usize::try_from(cy * self.width + cx).unwrap_or(0)
    }

    /// Elevation at a cell; out-of-range coordinates clamp to the edge.
    #[must_use]
    pub fn get(&self, x: i32, y: i32) -> HeightMm {
        HeightMm::new(self.height_mm[self.index(x, y)])
    }

    /// Land cells per thousand (`logic/01` step 9 gate).
    #[must_use]
    pub fn land_fraction_permille(&self) -> u16 {
        let land = self.height_mm.iter().filter(|&&h| h > 0).count();
        let total = self.height_mm.len().max(1);
        u16::try_from(land * 1000 / total).unwrap_or(1000)
    }
}

/// `passes` separable box blurs of half-width `r` cells over a `w x h` field:
/// the edges clamp and each mean truncates.
fn box_blur(field: &mut [i64], w: i32, h: i32, r: i32, passes: u32) {
    let idx = |x: i32, y: i32| usize::try_from(y * w + x).unwrap_or(0);
    let norm = i64::from(2 * r + 1);
    let mut rows = field.to_vec();
    for _ in 0..passes {
        for y in 0..h {
            for x in 0..w {
                let along = (-r..=r).map(|d| field[idx((x + d).clamp(0, w - 1), y)]);
                rows[idx(x, y)] = along.sum::<i64>() / norm;
            }
        }
        for y in 0..h {
            for x in 0..w {
                let across = (-r..=r).map(|d| rows[idx(x, (y + d).clamp(0, h - 1))]);
                field[idx(x, y)] = across.sum::<i64>() / norm;
            }
        }
    }
}

/// Runs the skeleton continent stage at attempt 0.
///
/// Steps, in the `logic/01` order: seed plates on a 2x domain, run the
/// coupled tectonics loop, apply isostatic base elevation, cut the coastline
/// at sea level, then upsample 4 km to 1 km with noise refinement.
#[must_use]
pub fn generate_continent(seed: u64, config: GenerateConfig) -> ContinentGrid {
    generate_continent_attempt(seed, config, 0)
}

/// Everything the continent stage knows, threaded to bundles and areas
/// (feature 03 §Q2 — closes the computes-and-discards seam).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Continent {
    /// The accepted 1 km continent grid.
    pub grid: ContinentGrid,
    /// Per-cell climate fields for [`Continent::grid`].
    pub climate: climate::ContinentClimate,
    /// The drainage tree and per-cell loads routed over [`Continent::grid`].
    pub hydrology: hydrology::ContinentHydrology,
}

/// Runs the continent stage for one attempt and packages the context.
///
/// Runs exactly the sequence `generate_world` runs on acceptance:
/// [`generate_continent_attempt`], then [`climate::climate`], then
/// [`hydrology::hydrology`] over the result — so callers get one continent
/// context instead of computing climate and hydrology again themselves.
#[must_use]
pub fn build_continent(seed: u64, config: GenerateConfig, attempt: u8) -> Continent {
    let grid = generate_continent_attempt(seed, config, attempt);
    let clim = climate::climate(&grid, config.latitude_band());
    let hydro = hydrology::hydrology(&grid, &clim);
    Continent {
        grid,
        climate: clim,
        hydrology: hydro,
    }
}

/// Runs the continent stage for one validation attempt.
///
/// `attempt` feeds the subseed derivation, so a continent rejected by the
/// step-9 gate is regenerated deterministically rather than randomly
/// (`logic/01` §Q9).
#[must_use]
pub fn generate_continent_attempt(seed: u64, config: GenerateConfig, attempt: u8) -> ContinentGrid {
    generate_with_profile(seed, config, attempt, Profile::Legacy)
}

/// Fine-source macro geography for one deterministic validation attempt.
/// The opt-in terrain recipe varies mountain crests and retains differences
/// across deep rifts; ordinary generation keeps its established profile.
#[must_use]
pub fn generate_continent_attempt_fine(
    seed: u64,
    config: GenerateConfig,
    attempt: u8,
) -> ContinentGrid {
    generate_with_profile(seed, config, attempt, Profile::Fine)
}

/// Recipe-5 macro geography: the fine tectonic profile with elliptical,
/// jittered crust zones ([`plates::seed_plates_round`]).
#[must_use]
pub fn generate_continent_attempt_formed(
    seed: u64,
    config: GenerateConfig,
    attempt: u8,
) -> ContinentGrid {
    generate_with_profile(seed, config, attempt, Profile::Formed)
}

/// The macro geography a continent is generated with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Profile {
    /// Legacy terrain, byte for byte.
    Legacy,
    /// The fine source: segmented mountain crests and continuous rift floors.
    Fine,
    /// Recipe 5 on: [`Profile::Fine`] with elliptical, jittered crust zones,
    /// continuous drift directions and curved plate margins.
    Formed,
}

#[allow(clippy::cast_possible_wrap)]
fn generate_with_profile(
    seed: u64,
    config: GenerateConfig,
    attempt: u8,
    profile: Profile,
) -> ContinentGrid {
    let vis_w = config.size_km().width as i32;
    let vis_h = config.size_km().height as i32;

    // Step 1: plates on a domain twice the visible continent.
    let sim = SimExtent::around(vis_w, vis_h);
    let round = profile == Profile::Formed;
    let plates = if round {
        plates::seed_plates_round(seed, sim, attempt)
    } else {
        plates::seed_plates(seed, sim, attempt)
    };

    // Step 2: coupled tectonics.
    let uplift = tectonics::run(seed, &plates, sim, SKELETON_STEPS, profile);

    // Step 3: isostasy plus accumulated uplift, on the 4 km grid.
    // Crust is sampled through a warped Voronoi so plate boundaries are not
    // straight lines, then blurred into a shelf gradient so the continent
    // meets the ocean over tens of kilometres rather than one 4 km cell.
    let binary: Vec<i32> = plates::owners(seed, &plates, sim, round)
        .into_iter()
        .map(|id| {
            let continental = plates
                .iter()
                .find(|p| p.id == id)
                .is_some_and(|p| p.crust == plates::CrustType::Continental);
            i32::from(continental) * CONTINENTALITY_FULL
        })
        .collect();
    let mut continentality = shelf_gradient(&binary, sim.width, sim.height);

    // Blend the plate field with a centred mask, weighting the mask twice.
    //
    // Multiplying by the mask instead leaves the result at the mercy of which
    // plates happen to sit in the middle: with only eight plates on a small
    // domain, often none does, and attempt 0 of the micro world came out 169
    // per mille land. Blending guarantees the core is above sea level while
    // the plates still shape the margins, which is where the ragged coast and
    // the offshore islands come from.
    for y in 0..sim.height {
        for x in 0..sim.width {
            let i = usize::try_from(y * sim.width + x).unwrap_or(0);
            let m = continental_mask(x, y, sim.width, sim.height);
            continentality[i] = (continentality[i] + 2 * m) / 3;
        }
    }

    let coarse: Vec<i32> = (0..sim.height)
        .flat_map(|y| (0..sim.width).map(move |x| (x, y)))
        .map(|(x, y)| {
            let i = usize::try_from(y * sim.width + x).unwrap_or(0);
            graded_base_mm(continentality[i]).saturating_add(uplift[i])
        })
        .collect();

    // Step 4: upsample to the 1 km working grid, noise-refined. The visible
    // continent is the centre of the domain.
    let (off_x, off_y) = sim.margin_km(vis_w, vis_h);

    let mut height_mm = Vec::with_capacity(usize::try_from(vis_w * vis_h).unwrap_or(0));
    for y in 0..vis_h {
        for x in 0..vis_w {
            let mut h = sample_coarse(&coarse, sim, x + off_x, y + off_y);

            // Noise refinement, applied on both sides of sea level.
            //
            // Restricting detail to land left the sea floor as pure bilinear
            // interpolation, so the sea-level contour followed the 4 km grid
            // and the coast came out as rectangular steps. Perturbing the
            // shelf too is what produces bays and headlands.
            //
            // Amplitude tapers with depth: the abyssal floor stays smooth
            // while the shelf and the coast get the full swing.
            // Amplitude must stay well under the coastal plain's own height.
            // At 60-200 m it swamped a 107 m plain and drowned half of it;
            // the point of this noise is a ragged coast, not new terrain.
            let shelf = 1_024 - (h.abs() / 400).clamp(0, 1_024);
            let amp = 12_000 + 38_000 * i64::from(shelf) / 1_024;
            let detail = i64::from(fbm(
                seed ^ 0x00DE_7A11 ^ (u64::from(attempt) << 48),
                x,
                y,
                24,
                5,
            ));
            #[allow(clippy::cast_possible_truncation)]
            let detail_mm = (detail * amp / 32_768) as i32;
            h = h.saturating_add(detail_mm);

            if rim_forced_ocean(x, y, vis_w, vis_h, RIM_MARGIN) {
                h = h.min(-1);
            }
            height_mm.push(h);
        }
    }

    // Smooth 1 km hillslopes across the full continent. Valley incision runs
    // later on the shared 100 m surface, across tile boundaries.
    erode::erode_continent(&mut height_mm, vis_w, vis_h);

    ContinentGrid {
        width: vis_w,
        height: vis_h,
        height_mm,
    }
}

/// Bilinear sample of the 4 km grid at 1 km resolution, in fixed point.
fn sample_coarse(coarse: &[i32], sim: SimExtent, km_x: i32, km_y: i32) -> i32 {
    let gx = (km_x / SIM_CELL_KM).clamp(0, sim.width - 1);
    let gy = (km_y / SIM_CELL_KM).clamp(0, sim.height - 1);
    let gx1 = (gx + 1).min(sim.width - 1);
    let gy1 = (gy + 1).min(sim.height - 1);

    let fx = i64::from(km_x.rem_euclid(SIM_CELL_KM)) * 65536 / i64::from(SIM_CELL_KM);
    let fy = i64::from(km_y.rem_euclid(SIM_CELL_KM)) * 65536 / i64::from(SIM_CELL_KM);

    let at = |x: i32, y: i32| i64::from(coarse[usize::try_from(y * sim.width + x).unwrap_or(0)]);
    let top = at(gx, gy) + (((at(gx1, gy) - at(gx, gy)) * fx) >> 16);
    let bottom = at(gx, gy1) + (((at(gx1, gy1) - at(gx, gy1)) * fx) >> 16);

    #[allow(clippy::cast_possible_truncation)]
    {
        (top + (((bottom - top) * fy) >> 16)) as i32
    }
}

#[cfg(test)]
mod tests;
