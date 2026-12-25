//! The shared service state and its start-up: the configuration admitted,
//! the library and world opened and measured, the budgets fitted, and every
//! service wired to them before the listener binds.

use crate::admission::Resident;
use crate::error::{ServerError, ServerResult};
use crate::etag::{world_identity, Etags};
use crate::npc::NpcService;
use crate::overview::Overview;
use crate::query::WorldQuery;
use crate::refine_source::{BoundedSource, WARM_AREAS};
use crate::relief::Relief;
use crate::serve::ServeLimits;
use crate::sheet_map::{self, NpcAt, SheetMapping};
use crate::sites::Sites;
use crate::tactical::bake::Baker;
use crate::tactical::block::BlockSource;
use crate::tactical::prefetch::Prefetcher;
use crate::tactical::refine_blocks::RefineBlocks;
use crate::tactical::Tactical;
use crate::{ceiling, ServerConfig};
use std::sync::Arc;
use tektomancer_blocks::overlays::Overlays;
use tektomancer_blocks::sites::{Entrance, SiteOverlays};
use tektomancer_blocks::society::SocietyOverlays;
use tektomancer_people::shared::SharedSource;

/// Shared service state.
#[derive(Debug)]
pub struct AppState {
    /// Contract queries.
    pub query: WorldQuery,
    /// Overview renders and tiles.
    pub overview: Overview,
    /// NPC generation and the demo town.
    pub npc: NpcService,
    /// Tactical library, layouts and render caches.
    pub tactical: Tactical,
    /// Mid-zoom relief tiles past the overview's native zoom.
    pub relief: Relief,
    /// Gate on concurrent area builds ([`ServerConfig::area_builds`] permits).
    pub area_builds: tokio::sync::Semaphore,
    /// The world's settlements, plans and stored notables, when it has a
    /// `society/` directory (`tektomancer settle`, `tektomancer society build`).
    pub people: Option<Arc<tektomancer_people::World>>,
    /// The tactical prefetch queue and workers.
    pub prefetch: Prefetcher,
    /// The tactical bake queue, worker and finished tile sets.
    pub bake: Baker,
    /// The checked `--sheet-mapping`, applied to every NPC served.
    pub sheet_mapping: Option<SheetMapping>,
    /// What the opened world and library hold beyond the configured
    /// budgets, admitted at startup.
    pub resident: Resident,
    /// The admitted worst case of the budgets in force (fitted to the
    /// ceiling when there is one), bytes, without [`Self::resident`].
    pub admitted: u64,
    /// The ceiling it was admitted against, bytes.
    pub ceiling: u64,
    /// The connection limits in force (`--max-connections`, or the
    /// ceiling's).
    pub serve_limits: ServeLimits,
    /// The world's dungeon and cave sites, placed at open.
    pub sites: Sites,
}

fn internal(e: impl std::fmt::Display) -> ServerError {
    ServerError::Internal(e.to_string())
}

/// The world's society, when it has one, with its towns' plans drawn.
/// `before` measures what the world and library hold without a plan.
fn open_people(
    config: &ServerConfig,
    src: SharedSource,
    before: impl FnOnce() -> Resident,
) -> ServerResult<Option<Arc<tektomancer_people::World>>> {
    let society_dir = config.world.join("society");
    if !society_dir.join("settlements.json").exists() {
        return Ok(None);
    }
    let people = tektomancer_people::World::with_source(src, &society_dir).map_err(internal)?;
    // A ceiling sizes the plan cache before the warm-up fills it: fitted
    // first without the largest plan, which the warm-up draws, then again
    // in `AppState::open` with it.
    people.set_plan_budget(if config.memory_ceiling.is_some() {
        ceiling::warm_plan_budget(config, &before())
    } else {
        config.pipeline.plan_cache_bytes
    });
    // Towns and cities have the costliest plans: draw them now, so their
    // first tactical block is quick (goal 50): only plans that read
    // WARM_AREAS areas between them at once, so the areas in flight fit the
    // refine source (`refine_source` docs).
    people.warm_towns(WARM_AREAS);
    Ok(Some(Arc::new(people)))
}

/// Resident bytes (`tektomancer_people::people::plan_bytes`) of the largest town
/// plan drawn: the warm-up draws the most populous towns and cities first;
/// a world it drew nothing for has its most populous settlement's plan
/// drawn here.
fn largest_plan_bytes(w: &tektomancer_people::World) -> Option<u64> {
    if w.largest_plan_drawn() == 0 {
        let s = w
            .files
            .settlements
            .settlements
            .iter()
            .max_by_key(|s| (s.population, std::cmp::Reverse(s.id.get())))?;
        // A plan that cannot be drawn is never cached either.
        let _ = w.plan(s.id.get());
    }
    Some(w.largest_plan_drawn())
}

/// The world-derived tactical blocks (adapter A9; logic/16 §api-tactical):
/// the refined terrain of `src` under the society's layers and the sites'
/// entrances (logic/18 §site-entrance), which compose alone on a world
/// without `society/`.
fn block_source(
    config: &ServerConfig,
    src: SharedSource,
    society: Option<Arc<SocietyOverlays>>,
    sites: &Sites,
) -> RefineBlocks {
    let entrances = sites
        .all()
        .iter()
        .map(|s| {
            let [gsx, gsy] = s.entrance_gs();
            Entrance {
                gsx,
                gsy,
                cave: s.kind == tektomancer_dungeon::Kind::Cave,
            }
        })
        .collect();
    let society = society.map(|o| o as Arc<dyn Overlays>);
    let overlays = SiteOverlays::new(society, entrances);
    RefineBlocks::new(src, Arc::new(overlays), &config.pipeline)
}

impl AppState {
    /// Admits the configuration, loads and validates the tactical library,
    /// then opens the world.
    ///
    /// # Errors
    /// Admission, library validation, world loading or limit failures.
    pub fn open(config: &ServerConfig) -> ServerResult<Self> {
        // Without a ceiling the configured budgets are admitted up front;
        // with one they are fitted once the world and library are measured
        // (`ceiling`), before anything fills a cache.
        if config.memory_ceiling.is_none() {
            config.admit()?;
        }
        // Goal 69: a bad mapping refuses startup before the world loads.
        let sheet_mapping = config
            .sheet_mapping
            .as_deref()
            .map(SheetMapping::load)
            .transpose()?;
        let mut query = WorldQuery::open(&config.world, config.query)?;
        let mut tactical = Tactical::open(&config.library, query.world().seed(), config.tactical)?;
        // Request-keyed ETags (review 3.6-11).
        tactical.set_etags(Etags::new(
            &world_identity(&config.world)?,
            query.world().seed(),
            tactical.library_version(),
        ));
        // One source for blocks, plans and overlays, its decoded areas
        // bounded (review 3.6-8; `refine_source`).
        let src = SharedSource(Arc::new(
            BoundedSource::open(&config.world).map_err(internal)?,
        ));
        let measure = |largest_plan| {
            Resident::measure(
                tactical.library(),
                &config.world,
                query.cells(),
                largest_plan,
            )
        };
        let people = open_people(config, src.clone(), || measure(None))?;
        let resident = measure(people.as_deref().and_then(largest_plan_bytes));
        let fitted = ceiling::fit(config, &resident)?;
        let config = &fitted;
        config.admit()?;
        config.admit_resident(&resident)?;
        if config.memory_ceiling.is_some() {
            query.set_limits(config.query);
            tactical.set_limits(config.tactical);
            if let Some(w) = &people {
                w.set_plan_budget(config.pipeline.plan_cache_bytes);
            }
        }
        // logic/18 §site-place: placed here, before the listener binds, so
        // `/v1/health` never answers ahead of the site set.
        let sites = Sites::place(
            &query,
            people
                .as_deref()
                .map(|w| w.files.settlements.settlements.as_slice()),
            tactical.library(),
        )?;
        let society = people
            .as_ref()
            .map(|w| SocietyOverlays::open(Arc::clone(w)))
            .transpose()
            .map_err(internal)?
            .map(Arc::new);
        // logic/17 §land: relief tiles draw the same society the tactical
        // overlays compose, without the sites' entrances, which are
        // tactical detail.
        let land = society
            .as_ref()
            .map(|o| tektomancer_midzoom::Landscape::new(Arc::clone(o)));
        tactical.set_block_source(Box::new(block_source(config, src, society, &sites)));
        let overview = Overview::new(&query, config.overview)?;
        let relief = Relief::open_with(
            query.shared_world(),
            overview.pyramid().max_zoom,
            config.relief,
            land,
        )?;
        if let Some(world) = relief.shared_world() {
            tactical.set_tint_source(world);
        }
        // logic/17 §labels: tiles carry the gazetteer's names.
        if let Some(w) = &people {
            if let Some(file) = &w.files.gazetteer {
                let labels = relief.enable_labels(file, &w.files.settlements.settlements)?;
                overview.set_labels(labels);
            }
        }
        Ok(Self {
            admitted: config.admitted_bytes(),
            ceiling: config.ceiling(),
            serve_limits: config.serve,
            resident,
            sites,
            query,
            overview,
            relief,
            npc: NpcService::default(),
            tactical,
            area_builds: tokio::sync::Semaphore::new(config.area_builds.max(1)),
            people,
            prefetch: Prefetcher::new(config.prefetch_workers),
            bake: Baker::new(config.bake_workers, config.bake_result_bytes()),
            sheet_mapping,
        })
    }

    /// Sends a body holding NPCs through the sheet mapping, if any.
    ///
    /// # Errors
    /// Serialisation or mapping failures.
    pub fn npc_response<T: serde::Serialize>(
        &self,
        body: &T,
        at: NpcAt,
    ) -> ServerResult<axum::response::Response> {
        sheet_map::respond(self.sheet_mapping.as_ref(), body, at)
    }

    /// Plugs in the source of world-derived tactical blocks.
    #[must_use]
    pub fn with_block_source(mut self, source: Box<dyn BlockSource>) -> Self {
        self.tactical.set_block_source(source);
        self
    }
}
