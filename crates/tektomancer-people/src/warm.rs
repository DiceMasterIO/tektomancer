//! Drawing town plans ahead of the requests that need them.

use crate::people::World;
use crate::plans::{plan_estimate, PLAN_CACHE, PLAN_CACHE_BYTES};
use crate::terrain::CELL_M;
use crate::town;
use rayon::prelude::*;
use std::collections::BTreeSet;
use tektomancer_refine::Source;
use tektomancer_settle::model::{Settlement, Tier};

impl World {
    /// Draws and caches the plans of the most populous settlements of the
    /// tiers `keep` selects, with their interior salts, so the first
    /// tactical request near a town or city does not wait for its plan
    /// (goal 50). Plans are drawn most populous first, in batches drawn
    /// together (each plan still parallel inside) until the cache holds
    /// half its count or half its bytes ([`PLAN_CACHE_BYTES`]). A batch is
    /// the longest run of the next plans (at least one) that reads at most
    /// `max_areas` distinct areas ([`World::plan_areas`]), has at most one
    /// plan per rayon thread, and whose [`plan_estimate`]s fit the budget
    /// beside the cache, so its draws need not wait for each other.
    /// Failures are skipped: a plan that cannot be drawn fails again,
    /// visibly, on request.
    pub fn warm_plans(&self, keep: impl Fn(Tier) -> bool + Sync, max_areas: usize) {
        let mut todo: Vec<_> = self
            .files
            .settlements
            .settlements
            .iter()
            .filter(|s| keep(s.tier))
            .map(|s| {
                let reads = self.plan_areas(s);
                (s.population, s.id.get(), plan_estimate(s), reads)
            })
            .collect();
        todo.sort_unstable_by_key(|&(p, id, _, _)| (std::cmp::Reverse(p), id));
        todo.truncate(PLAN_CACHE / 2);
        let threads = rayon::current_num_threads().max(1);
        let mut rest = todo.as_slice();
        while !rest.is_empty() {
            let room = match self.cached_plan_bytes() {
                Ok(bytes) if bytes < PLAN_CACHE_BYTES / 2 => PLAN_CACHE_BYTES - bytes,
                _ => break,
            };
            let mut areas = BTreeSet::new();
            let (mut n, mut estimate) = (0, 0_u64);
            for (_, _, bytes, reads) in rest {
                let joined: BTreeSet<_> = areas.union(reads).copied().collect();
                let more = estimate + bytes;
                if n > 0 && (joined.len() > max_areas || n >= threads || more > room) {
                    break;
                }
                (areas, estimate) = (joined, more);
                n += 1;
            }
            let (batch, later) = rest.split_at(n);
            batch.par_iter().for_each(|&(_, id, _, _)| {
                if let Ok(plan) = self.plan(id) {
                    if let Some(b) = plan.as_ref().as_ref().and_then(|p| p.buildings.first()) {
                        let _ = plan.as_ref().as_ref().map(|p| p.interior_salt(b));
                    }
                }
            });
            rest = later;
        }
    }

    /// [`Self::warm_plans`] for the towns and cities.
    pub fn warm_towns(&self, max_areas: usize) {
        self.warm_plans(|t| matches!(t, Tier::Town | Tier::City), max_areas);
    }

    /// The areas, as (column, row), whose cells drawing `s`'s plan reads:
    /// those within its plan radius plus the terrain margin
    /// ([`town::TERRAIN_MARGIN_M`]) and one cell.
    #[must_use]
    pub fn plan_areas(&self, s: &Settlement) -> BTreeSet<(i64, i64)> {
        let reach = town::plan_radius_for(s) + town::TERRAIN_MARGIN_M + CELL_M;
        let (w, h) = self.src.cells_wide_high();
        let per_area = i64::from(tektomancer_core::AREA_CELLS);
        // World metres fit i64 and f64 exactly.
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        let area = |m: i64, d: f64, cells: i64| {
            let cell = ((m as f64 + d) / CELL_M).floor() as i64;
            cell.clamp(0, cells - 1).div_euclid(per_area)
        };
        let (x0, x1) = (area(s.x_m, -reach, w), area(s.x_m, reach, w));
        let (y0, y1) = (area(s.y_m, -reach, h), area(s.y_m, reach, h));
        (y0..=y1)
            .flat_map(|ay| (x0..=x1).map(move |ax| (ax, ay)))
            .collect()
    }
}
