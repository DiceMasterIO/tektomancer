//! Tektomancer's world-query contract and its HTTP service (goal-prompt goals 65–66).
//!
//! [`contract`] defines the versioned [`contract::CellSample`] every consumer
//! reads; [`query::WorldQuery`] produces it from a stored world with bounded
//! caches; [`routes::router`] serves it under `/v1`, together with the NPC
//! routes of [`npc`]. [`tactical`] serves battle maps under `/v1/tactical`.
//! See `API.md`.

// `code-prefs.md` §Q1 bans unwrap/expect *outside* `#[cfg(test)]`.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod admission;
pub mod bindings;
pub mod cache;
pub mod ceiling;
pub mod columnar;
pub mod contract;
pub mod derived;
pub mod dto;
pub mod error;
pub mod etag;
pub mod fine;
pub mod flight;
pub mod gazetteer;
pub mod npc;
pub mod npc_dto;
pub mod npcs;
pub mod overview;
pub mod people;
pub mod probe;
pub mod query;
pub mod realms;
pub mod refine_source;
pub mod relief;
pub mod routes;
pub mod schema;
pub mod serve;
pub mod sheet_map;
pub mod sites;
pub mod society_cells;
mod state;
pub mod tactical;
#[cfg(test)]
#[path = "../../../tests/support/temp.rs"]
mod temp;
pub mod tiles;
pub mod versions;

pub use contract::{CellSample, PointSample, CONTRACT_VERSION};
pub use error::{ServerError, ServerResult};
pub use overview::OverviewLimits;
pub use query::{QueryLimits, WorldQuery};
pub use relief::ReliefLimits;
pub use routes::router;
pub use state::AppState;
pub use tactical::block::{BlockError, BlockSource};
pub use tactical::{Tactical, TacticalLimits};

use std::path::PathBuf;

/// The goal-prompt §8 memory ceiling; configured budgets must fit inside
/// it unless `--memory-mib` sets another ([`ServerConfig::memory_ceiling`]).
pub const MEMORY_CEILING_BYTES: u64 = 16 << 30;

/// Everything needed to serve one world.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// World directory (holds `world.json`).
    pub world: PathBuf,
    /// Query cache budgets.
    pub query: QueryLimits,
    /// Overview limits and cache budgets.
    pub overview: OverviewLimits,
    /// Tactical asset library directory (`--library`).
    pub library: PathBuf,
    /// Tactical request limits and cache budgets.
    pub tactical: TacticalLimits,
    /// Mid-zoom relief tile cache budget.
    pub relief: ReliefLimits,
    /// Area bodies built at once; further `/area/.../cells` requests wait.
    pub area_builds: usize,
    /// Connection limits.
    pub serve: serve::ServeLimits,
    /// Tactical prefetch worker threads (goal 67; 0 disables prefetch).
    pub prefetch_workers: usize,
    /// Tactical bake worker threads (`--bake-workers`, 0 or 1; 0 disables
    /// `POST /v1/tactical/bake`).
    pub bake_workers: usize,
    /// Budget for finished bake tile sets, MiB (`--bake-result-mib`).
    pub bake_result_mib: usize,
    /// Sheet mapping file (`--sheet-mapping`, goal 69): reshapes every NPC
    /// the server sends; `None` serves Tektomancer's own shape.
    pub sheet_mapping: Option<PathBuf>,
    /// The tactical pipeline's budgets (compositions, composed and refined
    /// blocks, town plans).
    pub pipeline: admission::PipelineLimits,
    /// Per-process memory ceiling, bytes (`--memory-mib`,
    /// `TEKTOMANCER_MEMORY_MIB`): admission holds the worst case under it and every
    /// unpinned budget derives from it ([`ceiling::fit`]). `None` admits
    /// against [`MEMORY_CEILING_BYTES`] and keeps every budget as set.
    pub memory_ceiling: Option<u64>,
    /// Budgets set by a flag, which a ceiling leaves alone.
    pub pinned: ceiling::Pinned,
}

/// Worst-case transient bytes of one `/area/.../cells` build: 262,144
/// contract samples, their columns and the encoded body.
pub const AREA_BUILD_BYTES: u64 = 512 << 20;

/// Largest response body a connection can hold while a client reads it
/// (the ~38 MB JSON area body, rounded up).
pub const MAX_BODY_BYTES: u64 = 48 << 20;

impl ServerConfig {
    /// Default limits for `world`.
    #[must_use]
    pub fn new(world: PathBuf) -> Self {
        Self {
            world,
            query: QueryLimits::default(),
            overview: OverviewLimits::default(),
            library: PathBuf::from(tactical::DEFAULT_LIBRARY),
            tactical: TacticalLimits::default(),
            relief: ReliefLimits::default(),
            area_builds: 2,
            serve: serve::ServeLimits::default(),
            prefetch_workers: tactical::prefetch::DEFAULT_WORKERS,
            bake_workers: tactical::bake::DEFAULT_WORKERS,
            bake_result_mib: tactical::bake::DEFAULT_RESULT_MIB,
            sheet_mapping: None,
            pipeline: admission::PipelineLimits::default(),
            memory_ceiling: None,
            pinned: ceiling::Pinned::default(),
        }
    }

    /// The ceiling admission holds the worst case under.
    #[must_use]
    pub fn ceiling(&self) -> u64 {
        self.memory_ceiling.unwrap_or(MEMORY_CEILING_BYTES)
    }

    /// Worst-case resident bytes: every cache full, the decoded pyramid base,
    /// `area_builds` transient area builds (samples, columns, encoding, and
    /// the 3 × 3 neighbourhood load for coast derivation), one buffered
    /// response body per open connection, and the tactical caches plus one
    /// transient render in the request lane and, with prefetch workers, one
    /// in the prefetch lane, and, with bake workers, the bake lane
    /// ([`tactical::bake::admitted_bytes`]).
    #[must_use]
    pub fn admitted_bytes(&self) -> u64 {
        let base = u64::from(self.overview.tile_base_px).pow(2) * 3;
        let caches = self.query.total() as u64 + 2 * self.overview.cache_bytes as u64;
        let builds = self.area_builds.max(1) as u64 * AREA_BUILD_BYTES;
        let bodies = self.serve.max_connections.max(1) as u64 * MAX_BODY_BYTES;
        caches
            .saturating_add(base)
            .saturating_add(builds)
            .saturating_add(bodies)
            .saturating_add(self.tactical.admitted_bytes())
            .saturating_add(if self.prefetch_workers > 0 {
                self.tactical.transient_render_bytes()
            } else {
                0
            })
            .saturating_add(self.relief.cache_bytes as u64 + relief::RELIEF_WORKING_BYTES)
            .saturating_add(tactical::bake::admitted_bytes(
                &self.tactical,
                self.bake_workers,
                self.bake_result_bytes(),
            ))
            .saturating_add(admission::pipeline_bytes(&self.pipeline))
    }

    /// The finished bake tile sets' budget, bytes.
    #[must_use]
    pub const fn bake_result_bytes(&self) -> u64 {
        (self.bake_result_mib as u64).saturating_mul(1 << 20)
    }

    /// Refuses configurations whose worst case exceeds [`Self::ceiling`],
    /// and a bake result budget too small for one worst-case cell set.
    ///
    /// # Errors
    /// [`ServerError::ResourceLimit`].
    pub fn admit(&self) -> ServerResult<()> {
        let one_set = tactical::bake::worst_set_bytes();
        if self.bake_workers > 0 && self.bake_result_bytes() < one_set {
            return Err(ServerError::ResourceLimit(format!(
                "--bake-result-mib {} cannot hold one baked cell ({one_set} bytes at worst)",
                self.bake_result_mib
            )));
        }
        let (need, ceiling) = (self.admitted_bytes(), self.ceiling());
        if need > ceiling {
            return Err(ServerError::ResourceLimit(format!(
                "configured budgets need {need} bytes, above the {ceiling}-byte ceiling"
            )));
        }
        Ok(())
    }

    /// Admits the configuration together with what the opened world and
    /// library hold (review 3.6-8).
    ///
    /// # Errors
    /// [`ServerError::ResourceLimit`] naming each resident term.
    pub fn admit_resident(&self, resident: &admission::Resident) -> ServerResult<()> {
        let (need, ceiling) = (
            self.admitted_bytes().saturating_add(resident.total()),
            self.ceiling(),
        );
        if need > ceiling {
            return Err(ServerError::ResourceLimit(format!(
                "configured budgets ({} bytes) plus this world and library ({} bytes: library {}, \
                 society {}, shore {}, plans {}) need {need} bytes, above the \
                 {ceiling}-byte ceiling; lower --area-cache-mib or --fine-cache-mib, or set \
                 --memory-mib",
                self.admitted_bytes(),
                resident.total(),
                resident.library,
                resident.society,
                resident.shore,
                resident.plans
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The worst case of the defaults, and what each budget adds to it, MiB.
    #[test]
    fn every_budget_is_admitted() {
        let config = || ServerConfig::new("unused".into());
        let mib = |c: &ServerConfig| c.admitted_bytes() >> 20;
        assert_eq!(mib(&config()), 14_422);
        assert!(config().admit().is_ok());
        type Edit = fn(&mut ServerConfig);
        let edits: [(Edit, u64); 11] = [
            (|c| c.query.area_bytes += 64 << 20, 64),
            (|c| c.query.derived_bytes += 64 << 20, 64),
            (|c| c.query.fine_bytes += 64 << 20, 64),
            // PNGs and tiles each.
            (|c| c.overview.cache_bytes += 64 << 20, 128),
            (|c| c.overview.tile_base_px = 8_192, 144),
            (|c| c.relief.cache_bytes += 64 << 20, 64),
            (|c| c.area_builds += 1, 512),
            (|c| c.serve.max_connections += 1, 48),
            (|c| c.tactical.encoded_cache_bytes += 64 << 20, 192),
            (|c| c.tactical.max_body_bytes += 64 << 20, 64 + 9 * 2 * 64),
            (|c| c.bake_result_mib += 64, 64),
        ];
        for (i, (edit, added)) in edits.into_iter().enumerate() {
            let mut more = config();
            edit(&mut more);
            assert_eq!(mib(&more) - mib(&config()), added, "edit {i}");
        }
        // A lane without workers renders nothing.
        let mut idle = config();
        idle.prefetch_workers = 0;
        let lane = config().admitted_bytes() - idle.admitted_bytes();
        assert_eq!(lane, idle.tactical.transient_render_bytes());
        idle.bake_workers = 0;
        assert_eq!(mib(&config()) - mib(&idle), 1_536 + 1_994);
    }

    /// 363 MiB hold the largest baked cell; without baking none is needed.
    #[test]
    fn the_bake_budget_holds_one_cell() {
        let mut config = ServerConfig::new("unused".into());
        config.bake_result_mib = 363;
        assert!(config.admit().is_ok());
        config.bake_result_mib = 362;
        assert!(matches!(config.admit(), Err(ServerError::ResourceLimit(_))));
        config.bake_workers = 0;
        assert!(config.admit().is_ok());
    }
}
