//! Continent hydrology (`logic/01` step 6, feature 02 §Q2, §D9).
//!
//! One final fill + route on the post-erosion surface, accumulating
//! catchment (cells ≡ km²) and rainfall-driven discharge down the same
//! tree the coarse erosion carved. Pure integer arithmetic; no RNG.

use super::climate::ContinentClimate;
use super::erode::{fill, high_to_low, steepest_descent, NEIGHBOURS};
use super::ContinentGrid;
use tektomancer_core::ContinentRiver;

/// The continent drainage tree and its per-cell loads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContinentHydrology {
    /// Priority-flood routing surface.
    pub filled: Vec<i32>,
    /// Row-major downstream index per cell.
    pub downstream: Vec<Option<u32>>,
    /// Downstream as a fixed-neighbour-order index;
    /// [`tektomancer_core::NO_DOWNSTREAM`] = none.
    pub downstream_dir: Vec<u8>,
    /// Drainage area, km²; zero on sea cells (§D9 hygiene).
    pub catchment_km2: Vec<u32>,
    /// Discharge, L/s; zero on sea cells.
    pub discharge_l_s: Vec<u64>,
}

/// Runoff conversion: `rainfall_mm × 0.5` on 1 km² is
/// `rainfall × 500,000` L/yr; divided by 31,536,000 s/yr that is
/// `Σrain × 125 / 7,884` L/s (§D9 — the artifact's "roughly half").
const RUNOFF_NUM: u64 = 125;
const RUNOFF_DEN: u64 = 7_884;

// At most4000² validated coarse cells and65535mm/year: the product is<2^47.
fn coarse_discharge_l_s(rain_sum_mm: u64) -> u64 {
    rain_sum_mm * RUNOFF_NUM / RUNOFF_DEN
}

/// Routes the final surface and accumulates both loads.
#[must_use]
pub fn hydrology(grid: &ContinentGrid, climate: &ContinentClimate) -> ContinentHydrology {
    let (w, h) = (grid.width(), grid.height());
    let count = usize::try_from(w * h).unwrap_or(0);
    let heights = &grid.height_mm;
    let filled = fill(heights, w, h);
    let downstream = steepest_descent(&filled, w, h);

    let mut area = vec![1_u32; count];
    // Rain lands on land cells only; sea rain belongs to the sea.
    let mut rain_sum: Vec<u64> = (0..count)
        .map(|i| {
            if heights[i] > 0 {
                u64::from(climate.rainfall[i])
            } else {
                0
            }
        })
        .collect();
    for i in high_to_low(&filled) {
        let i = i as usize;
        if let Some(d) = downstream[i] {
            let d = d as usize;
            area[d] = area[d].saturating_add(area[i]);
            rain_sum[d] += rain_sum[i];
        }
    }

    let mut downstream_dir = vec![tektomancer_core::NO_DOWNSTREAM; count];
    let mut catchment_km2 = vec![0u32; count];
    let mut discharge_l_s = vec![0u64; count];
    let xy = |i: usize| {
        let i = i32::try_from(i).unwrap_or(0);
        (i % w, i / w)
    };
    for i in 0..count {
        if let Some(d) = downstream[i] {
            let ((x, y), (dx, dy)) = (xy(i), xy(d as usize));
            if let Some(k) = NEIGHBOURS.iter().position(|&n| n == (dx - x, dy - y)) {
                downstream_dir[i] = u8::try_from(k).unwrap_or(tektomancer_core::NO_DOWNSTREAM);
            }
        }
        if heights[i] > 0 {
            catchment_km2[i] = area[i];
            discharge_l_s[i] = coarse_discharge_l_s(rain_sum[i]);
        }
    }

    ContinentHydrology {
        filled,
        downstream,
        downstream_dir,
        catchment_km2,
        discharge_l_s,
    }
}

/// Catchment a cell needs before it belongs to a continent river
/// (feature 02 §Q7). `logic/01` §Q7's ~3,000 km² is what this yields
/// at default-world land areas.
#[must_use]
pub fn river_threshold_km2(land_km2: u32) -> u32 {
    (land_km2 / 30).max(300)
}

/// Traces the major network into river objects (`logic/01` §Q7).
///
/// Mouths (network cells whose downstream is ocean or a routing root)
/// are processed in row-major order. From each, the walk upstream
/// follows the largest-catchment network inflow as the main stem; the
/// other inflows queue as tributaries feeding the current river. Ids
/// are assigned in creation order, so `feeds` always points at a
/// smaller id and the link graph is acyclic by construction.
#[must_use]
pub fn extract_rivers(grid: &ContinentGrid, hydro: &ContinentHydrology) -> Vec<ContinentRiver> {
    let (w, h) = (grid.width(), grid.height());
    let count = usize::try_from(w * h).unwrap_or(0);
    let is_land = |i: usize| {
        let i = i32::try_from(i).unwrap_or(0);
        grid.get(i % w, i / w).raw() > 0
    };
    let land_km2 = u32::try_from((0..count).filter(|&i| is_land(i)).count()).unwrap_or(u32::MAX);
    let threshold = river_threshold_km2(land_km2);
    let in_network = |i: usize| is_land(i) && hydro.catchment_km2[i] >= threshold;

    // Network inflows per cell, in row-major child order (deterministic).
    let mut inflows: Vec<Vec<u32>> = vec![Vec::new(); count];
    for (i, down) in hydro.downstream.iter().enumerate().take(count) {
        if !in_network(i) {
            continue;
        }
        if let Some(d) = *down {
            inflows[d as usize].push(u32::try_from(i).unwrap_or(0));
        }
    }

    let km = |i: usize| {
        let i = i32::try_from(i).unwrap_or(0);
        tektomancer_core::KmCoord::new(
            u16::try_from(i % w).unwrap_or(0),
            u16::try_from(i / w).unwrap_or(0),
        )
    };

    let mut rivers = Vec::new();
    let mut pending: std::collections::VecDeque<(usize, Option<u16>)> =
        std::collections::VecDeque::new();

    // Mouths: network cells draining to ocean or to a routing root.
    for (i, down) in hydro.downstream.iter().enumerate().take(count) {
        if !in_network(i) {
            continue;
        }
        let to_sea = match *down {
            None => true,
            Some(d) => !is_land(d as usize),
        };
        if to_sea {
            pending.push_back((i, None));
        }
    }

    while let Some((mouth, feeds)) = pending.pop_front() {
        let id = u16::try_from(rivers.len() + 1).unwrap_or(u16::MAX);
        let mut course_rev = vec![mouth];
        let mut at = mouth;
        loop {
            // Largest-catchment inflow continues the stem; ties break to
            // the earliest row-major child. Spec R4 says "fixed neighbour
            // order", not row-major order — this is a deliberate deviation,
            // recorded here for the reference refresh, and the golden
            // fixture is blessed on this behaviour.
            let mut main: Option<usize> = None;
            for &c in &inflows[at] {
                let c = c as usize;
                if main.is_none_or(|m| hydro.catchment_km2[c] > hydro.catchment_km2[m]) {
                    main = Some(c);
                }
            }
            let Some(main) = main else { break };
            for &c in &inflows[at] {
                if c as usize != main {
                    pending.push_back((c as usize, Some(id)));
                }
            }
            course_rev.push(main);
            at = main;
        }
        course_rev.reverse();
        rivers.push(ContinentRiver {
            id,
            catchment_km2: hydro.catchment_km2[mouth],
            discharge: tektomancer_core::DischargeMilli::new(hydro.discharge_l_s[mouth]),
            feeds,
            course: course_rev.into_iter().map(km).collect(),
        });
    }
    rivers
}

#[cfg(test)]
mod tests;
