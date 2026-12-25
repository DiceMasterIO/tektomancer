---
generated_at_commit: b6cae7350f6b
generated_date: 2026-10-13
capstone_version: 7.0.1
content_hash: e2ed331e1a2b
paths_covered:
  - ":(top)crates/tektomancer-cli/src/**"
  - ":(top)crates/tektomancer/src/**"
  - ":(top)crates/tektomancer-gen/src/orchestrator.rs"
  - ":(top)crates/tektomancer-gen/src/orchestrator/**"
  - ":(top)crates/tektomancer-settle/src/**"
  - ":(top)crates/tektomancer-society/src/**"
  - ":(top)crates/tektomancer-people/src/**"
  - ":(top)crates/tektomancer-npc/src/**"
  - ":(top)crates/tektomancer-town/src/**"
  - ":(top)crates/tektomancer-blocks/src/**"
  - ":(top)crates/tektomancer-refine/src/**"
  - ":(top)crates/tektomancer-tactical/src/**"
  - ":(top)crates/tektomancer-scene/src/**"
  - ":(top)crates/tektomancer-dungeon/src/**"
  - ":(top)crates/tektomancer-midzoom/src/**"
  - ":(top)crates/tektomancer-art-import/src/**"
  - ":(top)crates/tektomancer-server/src/**"
  - ":(top)apps/viewer/src/**"
  - ":(top)tools/art-gen/safety.mjs"
---

# Data flow

The pipeline has two halves. Three offline CLI batches write files under one world directory: `tektomancer generate`, `tektomancer settle` and `tektomancer society build` (`crates/tektomancer-cli/src/main.rs:365`, `crates/tektomancer-cli/src/society.rs:1`). `tektomancer-server` reads those files and computes everything else per request, behind bounded in-memory caches (`crates/tektomancer-server/src/lib.rs:209`). Physical generation internals (tectonics, formation recipes, the hydrology solve) are covered in `logic/01`–`02` and `01-architecture.md`. This chapter traces them only as far as their published files.

## Lifecycles

### Persisted vs computed

| Product | Persisted on disk (writer) | Computed on demand (reader) |
|---|---|---|
| Manifest | `world.json`, renamed into place last (`crates/tektomancer-gen/src/orchestrator/publication.rs:122`, `crates/tektomancer-core/src/formats/manifest.rs:88`) | — |
| Area cells/objects | `areas/<ax>_<ay>/cells.bin`, `objects.bin` (`crates/tektomancer-gen/src/orchestrator/final_writes.rs:97`) | Decoded per request into `WorldQuery.areas` (`crates/tektomancer-server/src/query.rs:153`) |
| Area water forms | `areas/<ax>_<ay>/water.bin`, formed recipes only (`crates/tektomancer-gen/src/orchestrator/final_writes.rs:168`) | — |
| Hydrology tables | `hydrology/*.bin` (`crates/tektomancer-gen/src/orchestrator/global_output.rs:54`) | — |
| Continent | `continent/overview.bin`, `continent/objects.bin` (`crates/tektomancer-gen/src/orchestrator/final_writes.rs:182`, `crates/tektomancer-gen/src/orchestrator.rs:280`) | — |
| Fine terrain | `terrain/fine.bin`, copied from the staged source (`crates/tektomancer-core/src/formats/manifest.rs:43`, `crates/tektomancer-gen/src/orchestrator.rs:179`) | Per-area windows in `WorldQuery.windows` (`crates/tektomancer-server/src/query.rs:198`) |
| Settlements, roads, realms, names, gazetteer, land use | `society/settlements.json`, `roads.json`, `realms.json`, `names.json`, `gazetteer.json`, `landuse.bin`, `realms.bin`, `roads.bin`, `stats.json` (`crates/tektomancer-settle/src/lib.rs:63`) | Rasters decoded once at server start (`crates/tektomancer-server/src/society_cells.rs:59`); `gazetteer.json` and `realms.json` read once into `SocietyFiles` (`crates/tektomancer-people/src/files.rs:40`, `crates/tektomancer-people/src/files.rs:109`) |
| Society simulation | `society/society.json` (`crates/tektomancer-people/src/build.rs:49`) | Loaded once at server start (`crates/tektomancer-people/src/plans.rs:107`) |
| Notables | `society/notables.json`, notables only (`crates/tektomancer-people/src/build.rs:50`) | Indexed by `NpcId` at start (`crates/tektomancer-people/src/plans.rs:63`) |
| Commoners, households, roster | Not stored | Regenerated per request by `Generator::with_notables` (`crates/tektomancer-people/src/plans.rs:174`, `crates/tektomancer-server/src/npcs/mod.rs:195`) |
| Town plans | Not stored (computed during `society build`, then discarded) | `World::plan`, LRU of 64 (`crates/tektomancer-people/src/plans.rs:11`, `crates/tektomancer-people/src/plans.rs:161`) |
| Refined tactical blocks | Not stored | `Pipeline.cache`, 256 cells (`crates/tektomancer-blocks/src/pipeline.rs:110`, `crates/tektomancer-server/src/tactical/refine_blocks.rs:24`) |
| Composed blocks, renders, PNG/WebP/JSON bodies | Not stored | `ByteLru` caches (`crates/tektomancer-server/src/tactical/mod.rs:168`) |
| Dungeons | Only by `tektomancer dungeon --out` (`crates/tektomancer-cli/src/dungeon.rs:94`) | Regenerated per request. Only the PNG is cached (`crates/tektomancer-server/src/tactical/dungeon.rs:76`). |
| Overview PNG and tiles (with or without society overlay and labels) | Not stored. A render goes through a temp scratch directory that is removed on drop (`crates/tektomancer-server/src/overview.rs:208`, `crates/tektomancer-server/src/overview.rs:228`). | `Overview.pngs`, `tiles` and `base` (`crates/tektomancer-server/src/overview/options.rs:77`) |
| Mid-zoom relief tiles | Not stored | `Relief.tiles` (`crates/tektomancer-server/src/relief.rs:123`) |
| Tactical asset library | `catalog.json` plus images, from `tektomancer tactical import` (`crates/tektomancer-art-import/src/lib.rs:96`) or the placeholder generator | Loaded and pre-scaled at start (`crates/tektomancer-server/src/tactical/mod.rs:199`) |

### 1. `tektomancer generate` (continent → areas → terrain)

1. CLI `run_generate` picks the source. `--terrain` defaults to `Fine` since recipe 9 (`crates/tektomancer-cli/src/main.rs:53`). Fine calls `generate_from_fine_recipe`, default recipe 9, and legacy calls `tektomancer::generate` (`crates/tektomancer-cli/src/generate.rs:85`, `crates/tektomancer-cli/src/generate.rs:95`, `crates/tektomancer-core/src/formats/manifest.rs:58`). Recipe 9 also selects its climate (`continent::climate9`) and the shared solve's rules (`hydrology::physics::SolvePhysics::for_recipe`, Budyko runoff, HAND to standing water, hashed flat ties).
2. The fine path admits resources and refuses an occupied output (`crates/tektomancer-gen/src/orchestrator/fine_delivery.rs:254`). It then loops over up to `CONTINENT_ATTEMPTS` candidates (`crates/tektomancer-gen/src/orchestrator/fine_delivery.rs:260`). Each candidate is either formed (`fine_formation::generate`, `:294`) or spectral then valley-carved (`fine_source::generate`, `:307`; `fine_valleys::carve`, `:330`). A candidate must pass the land gate and the river gate (`:369`). The accepted file goes to `generate_world_from_formed_terrain`. The private source stage is removed either way .
3. `generate_world_inner` (`crates/tektomancer-gen/src/orchestrator.rs:152`) does the following, in order:
   - admits resources (`:180`)
   - opens the transaction (`WorldOutput::begin`, `:191`) and copies the fine field in (`:193`)
   - runs the continent attempt loop with climate/hydrology/river gate (`:213`)
   - builds `SharedTerrain` (`:276`, `:285`) and writes prepared tiles per area to scratch (`:289`)
   - runs the shared water solve (`:297`) and builds the final index (`:316`)
4. Per area, the orchestrator composes cells and objects (`area_output::compose`, `:332`), applies ground ecology (`fine_materials::apply`, `:346`), then calls `write_area` (`:348`). `write_area` writes `cells.bin` and `objects.bin`. No block archive is written (retired in 1.0, OI-43); tactical blocks are built on demand by the server.
5. Next come water forms (`crates/tektomancer-gen/src/orchestrator/final_writes.rs:168`), global hydrology tables (`:373`), and the continent overview and objects (`:417`, `:423`).
6. `output.commit` renames the manifest last (`crates/tektomancer-gen/src/orchestrator/final_writes.rs:188`, `crates/tektomancer-gen/src/orchestrator/publication.rs:122`). The manifest's `settlement_count` is written as 0 (`crates/tektomancer-gen/src/orchestrator.rs:310`), and no later stage rewrites `world.json`.

### 2. `tektomancer settle` (settlements, roads, realms, land use)

1. `society::settle` calls `tektomancer_settle::generate` with a 16 GiB budget (`crates/tektomancer-cli/src/society.rs:28`, `crates/tektomancer-settle/src/grid.rs:15`).
2. `generate` loads the world. `load_grid` reads every area uncached (`World::read_area`) into one global `Grid` (`crates/tektomancer-settle/src/lib.rs:171`, `crates/tektomancer-settle/src/load.rs:20`).
3. `pipeline::run` (`crates/tektomancer-settle/src/pipeline.rs:56`) runs these stages, in order:
   - site tags, suitability and placement (`:58`)
   - realm seats, allegiance and primacy (`:68`)
   - cultures and settlement profiles (`:75`)
   - land use (`landuse::allocate`, `:81`)
   - cost surface and roads (`:82`)
   - crossings and passes (`:84`)
   - realm partition (`:86`)
   - naming (`naming::name_world`, `:96`), which also builds the gazetteer of named seas, bays, lakes, islands, capes, forests, marshes and ranges (`crates/tektomancer-settle/src/pipeline.rs:119`, `crates/tektomancer-settle/src/naming.rs:288`, `crates/tektomancer-settle/src/gazetteer/mod.rs:1`)
   - stats (`:106`)
4. `write` encodes every file before writing the first, then writes them one by one with `std::fs::write` into `<world>/society/` (`crates/tektomancer-settle/src/lib.rs:180`).

### 3. `tektomancer society build` (town plans, society, notables)

1. `society::run` calls `tektomancer_people::build` (`crates/tektomancer-cli/src/society.rs:42`, `crates/tektomancer-people/src/build.rs:46`).
2. `compute` opens a `SharedSource` and reads `settlements.json` and `roads.json` (`crates/tektomancer-people/src/build.rs:59`, `crates/tektomancer-people/src/files.rs:91`).
3. `plan_all` draws every settlement's plan on scoped threads, in chunks of 4 × the core count, keeping results in order (`crates/tektomancer-people/src/build.rs:132`).
   - Each plan samples terrain (`Surroundings::around`) and refined rivers from the world (`crates/tektomancer-people/src/town.rs:89`), then calls `tektomancer_town::generate` (`crates/tektomancer-people/src/town.rs:126`, `crates/tektomancer-town/src/plan/mod.rs:60`).
   - A refused plan is `Ok(None)`.
4. The plan buildings become `WorldSettlements.buildings` (`crates/tektomancer-people/src/build.rs:77`). Then `tektomancer_society::simulate_society` runs (`crates/tektomancer-people/src/build.rs:79`, `crates/tektomancer-society/src/lib.rs:135`). Its stages, in order:
   - economy (`crates/tektomancer-society/src/economy/mod.rs:118`)
   - government (`crates/tektomancer-society/src/politics/government.rs:21`)
   - history (`crates/tektomancer-society/src/history/run.rs:47`); the disaster stage then chains famines and plagues to their causes (`crates/tektomancer-society/src/history/disasters.rs:70`), and major events carry a unique `name`, a `backstory` and a `cause_kind` from `CAUSE_KINDS` (`crates/tektomancer-society/src/history/mod.rs:102`, `crates/tektomancer-society/src/history/mod.rs:102`, `crates/tektomancer-society/src/history/stories.rs:1`)
   - realm states (`crates/tektomancer-society/src/politics/realm.rs:118`)
   - relations (`crates/tektomancer-society/src/politics/relations.rs:94`)
   - per-settlement factions (`crates/tektomancer-society/src/politics/factions.rs:101`) and offices/roles (`crates/tektomancer-society/src/roles.rs:115`)
   - settlement hooks and region (realm) hooks (`crates/tektomancer-society/src/lib.rs:202`, `crates/tektomancer-society/src/lib.rs:207`)
5. `history.json`, `history_text.json`, `history_backstory.json`, `factions.json`, `roles.json` and the other tables are compile-time embedded inputs under `crates/tektomancer-society/data/`, not outputs (`crates/tektomancer-society/src/tables.rs:323`, `crates/tektomancer-society/src/tables.rs:326`, `crates/tektomancer-society/src/tables.rs:332`); `families::lint` rejects a history table whose families or slots do not match the code (`crates/tektomancer-society/src/tables.rs:392`, `crates/tektomancer-society/src/families.rs:1`). The simulated history is serialised inside `society.json` (`crates/tektomancer-society/src/lib.rs:126`).
6. Per settlement, buildings come from the plan (`BuildingSource::Plan`). Without a plan they come from the settlement's mix (`BuildingSource::Mix`) (`crates/tektomancer-people/src/build.rs:94`). Society roles become `NotableSlot`s, and `Generator::with_notables(...).population()` builds the population (`crates/tektomancer-people/src/build.rs:101`, `crates/tektomancer-npc/src/lib.rs:75`, `crates/tektomancer-npc/src/lib.rs:143`). Only `pop.npcs` (the notables) is kept.
7. `society.json` and then `notables.json` are written (`crates/tektomancer-people/src/build.rs:49`).

### 4. Server start

1. `main` runs `AppState::open` on a blocking thread, then binds and serves (`crates/tektomancer-server/src/main.rs:86`, `crates/tektomancer-server/src/main.rs:101`); `serve` stops on Ctrl-C or SIGTERM (`crates/tektomancer-server/src/main.rs:108`). Startup steps, in order:
   - memory admission against the 16 GiB ceiling (`crates/tektomancer-server/src/lib.rs:159`)
   - sheet mapping (`:207`)
   - `WorldQuery::open` (`:212`), which loads the world, the fine reader and the society rasters (`crates/tektomancer-server/src/query.rs:85`)
   - `Tactical::open`, which loads and validates the library stack and pre-scales textures for every ppsq (`crates/tektomancer-server/src/tactical/mod.rs:206`)
2. When `society/settlements.json` exists, `tektomancer_people::World::with_source` loads `society.json` and `notables.json` if present; `SocietyFiles` also reads `realms.json` and `gazetteer.json` when they exist (`crates/tektomancer-server/src/lib.rs:225`, `crates/tektomancer-people/src/plans.rs:107`). `warm_towns` then pre-draws plans for the most populous towns and cities, in batches that read at most 8 areas between them, until the plan cache holds half its 64 plans or 768 MiB (`crates/tektomancer-server/src/state.rs:95`, `crates/tektomancer-people/src/plans.rs:56`).
3. `SocietyOverlays::open` converts roads and crossings and reads `landuse.bin` (`crates/tektomancer-server/src/state.rs:106`, `crates/tektomancer-blocks/src/society/mod.rs:115`). The same overlays feed the relief `Landscape` (`crates/tektomancer-server/src/state.rs:217`).
4. `RefineBlocks`, over the society's overlays and the sites' entrances, becomes the block source (`crates/tektomancer-server/src/state.rs:28`). `Overview::new` sets up the overview (`:247`). `Relief::open` follows (`:248`), and its `ReliefWorld` doubles as the tactical world-tint source (`:255`). When the world has `society/gazetteer.json`, `Relief::enable_labels` builds the `Labeler` and the overview shares it (`:257`–`:262`).
5. Prefetch workers are not started at boot. The first `POST /prefetch` starts them (`crates/tektomancer-server/src/tactical/prefetch.rs:151`). The bake worker (`--bake-workers`, 0 or 1) is likewise started by the first accepted `POST /v1/tactical/bake` (`crates/tektomancer-server/src/tactical/bake.rs:198`, `crates/tektomancer-server/src/tactical/bake.rs:214`); `ServerConfig::admit` refuses a bake result budget too small for one worst-case set (`crates/tektomancer-server/src/lib.rs:186`).
6. Three independent `tektomancer::World` instances are loaded (`crates/tektomancer-server/src/query.rs:80`, `crates/tektomancer-people/src/shared.rs:26`, `crates/tektomancer-server/src/refine_source.rs:82`). Each keeps its own caches.

### 5. Tactical cell request (`GET /v1/tactical/cell/{gx}/{gy}[.png]`)

1. The handler parses `gx`/`gy`, ppsq and flags and builds a `BlockRequest`, then hands off to `blocking` (`spawn_blocking`) (`crates/tektomancer-server/src/tactical/world_routes.rs:114`, `crates/tektomancer-server/src/routes.rs:129`).
2. **PNG path** (`world_png_look`, `crates/tektomancer-server/src/tactical/cells.rs:132`):
   - Grows the request by `APRON` = 6 squares (`crates/tektomancer-server/src/tactical/cells.rs:23`, `crates/tektomancer-server/src/tactical/cells.rs:69`).
   - Gets the block from `RefineBlocks::block`, checking the composed cache first (`crates/tektomancer-server/src/tactical/refine_blocks.rs:239`).
   - Builds a cropped `RenderKey`: seed, origin anchor, BLAKE3 of the layout JSON, ppsq, grid, library version, crop and world grade (`crates/tektomancer-server/src/tactical/admit.rs:24`).
   - Calls `png` (`crates/tektomancer-server/src/tactical/mod.rs:338`).
3. **Cold block** (`compose`, `crates/tektomancer-server/src/tactical/refine_blocks.rs:117`):
   - A whole-cell request on open sea returns `NoBlock`.
   - `Pipeline::window` refines every covered cell on scoped threads, each through the per-cell cache, calling `tektomancer_refine::refine` (`crates/tektomancer-blocks/src/pipeline.rs:163`, `crates/tektomancer-blocks/src/pipeline.rs:110`, `crates/tektomancer-refine/src/block.rs:200`). `Ctx::gather` reads the saved shore class and sea distance of each gathered cell (`Source::shore`, `crates/tektomancer-refine/src/source.rs:136`; `coast_facts`, `crates/tektomancer-refine/src/context.rs:181`), which the coast and marsh signals use (`crates/tektomancer-refine/src/biome.rs:106`).
   - `assemble` joins the cells into one layout (`crates/tektomancer-blocks/src/pipeline.rs:194`).
   - `compose_all` runs the ways, fields and town providers concurrently and composes them in that fixed order (`crates/tektomancer-blocks/src/overlays/compose.rs:30`).
4. **Overlay providers:**
   - Ways: `tektomancer_ways::apply_ways` over roads filtered to a 600 m margin (`crates/tektomancer-blocks/src/society/mod.rs:174`, `crates/tektomancer-blocks/src/society/layers.rs:158`).
   - Fields: `tektomancer_fields::generate` over `landuse.bin` (`crates/tektomancer-blocks/src/society/layers.rs:411`, `crates/tektomancer-fields/src/window.rs:100`).
   - Town: `plans_near` calls `World::plan` for each settlement in reach (cached, drawn in parallel on a miss). Then `tektomancer_town::block::generate` and `fallback::resolve` cut that plan's squares for the window (`crates/tektomancer-blocks/src/society/town.rs:23`, `crates/tektomancer-blocks/src/society/town.rs:144`).
5. **Render.** `png` checks the `pngs` cache, then calls `raw` (`crates/tektomancer-server/src/tactical/raw.rs:107`). `raw` works through these steps:
   - checks the `renders` cache
   - waits on any in-flight render of the same key, then marks the key in-flight
   - takes the request-lane mutex
   - admits the layout (squares, pixels, work) (`crates/tektomancer-server/src/tactical/mod.rs:296`)
   - calls the compositor, which attaches a wall-occlusion mask to each light pool so light stops at closed walls (`crates/tektomancer-tactical/src/compose/mod.rs:271`, `crates/tektomancer-tactical/src/compose/light_los.rs:245`): `tektomancer_tactical::render_region`, or `render_region_tinted` with `world_grade=1` (`crates/tektomancer-tactical/src/compose/mod.rs:146`, `crates/tektomancer-tactical/src/compose/mod.rs:144`)
   - the PNG encode then runs under the single shared encode slot (`crates/tektomancer-server/src/tactical/mod.rs:347`)
6. **JSON path** (`world_body`, `crates/tektomancer-server/src/tactical/cells.rs:165`): checks the `bodies` cache, then runs block → `tektomancer_scene::build_scene` (`crates/tektomancer-scene/src/lib.rs:47`) → `TacticalBlockDto` → cache.
7. **Response.** `image` sets a strong `ETag` (BLAKE3), `Cache-Control: no-cache`, `X-Tektomancer-Cache: hit|miss` and `Server-Timing`. It answers 304 when `If-None-Match` matches (`crates/tektomancer-server/src/tactical/routes.rs:150`).
8. **Tiles** (`/cell/{gx}/{gy}/tiles/{z}/{x}/{y}.webp`, `crates/tektomancer-server/src/tactical/world_routes.rs:141`): checks the `tiles` cache, then the `pyramids` cache (built from `raw`), then cuts and WebP-encodes the tile (`crates/tektomancer-server/src/tactical/images.rs:23`).
9. **Scene** (`/cell/{gx}/{gy}/scene`): block → `build_scene` → NPC tokens placed from `notables_of` for each settlement whose buildings appear in the rules (`crates/tektomancer-server/src/tactical/scene.rs:130`). Scenes are not cached.
10. **Windows** (`/window`, `/window.png`, `/window/tiles/{z}/{x}/{y}.webp`) take up to 3 × 3 cells or 192 squares a side and go through the same path (`crates/tektomancer-server/src/tactical/world_routes.rs:266`, `crates/tektomancer-server/src/tactical/world_routes.rs:197`).

### 6. Prefetch (`POST /v1/tactical/prefetch`)

1. The handler calls `Prefetcher::submit` and answers 202 at once (`crates/tektomancer-server/src/tactical/routes.rs:63`, `crates/tektomancer-server/src/tactical/prefetch.rs:128`).
2. `submit` validates the radius (1..=2) and ppsq, and starts the workers if this is the first call. It walks `rings` nearest-first, clipped to the world (`crates/tektomancer-server/src/tactical/prefetch.rs:46`).
3. Each cell is reported as one of three statuses:
   - `Pending`: already known
   - `Dropped`: the queue holds `QUEUE_CELLS` = 64 jobs, or there are no workers
   - `Queued`
4. `image` is true only for the first `image_slots` cells, the number whose render and pyramid fit the caches beside the open cell (`crates/tektomancer-server/src/tactical/prefetch.rs:91`).
5. Workers (default 2, max 8) pop jobs and call `Tactical::warm`. `warm` fills the body cache, and when `image` is set also the render and pyramid in the prefetch lane (`crates/tektomancer-server/src/tactical/prefetch.rs:215`, `crates/tektomancer-server/src/tactical/prefetch.rs:236`). Keys equal the request keys, so a later request is a cache hit.
6. The viewer posts radius 1 whenever the cell changes (`apps/viewer/src/views/BlockView.tsx:48`).

### 7. Overview and relief tiles

1. `/v1/overview.png` (`crates/tektomancer-server/src/routes.rs:339`): `?overlay=society|none` resolves through `Overview::society`: absent, the layer follows the world (on when `society/` exists, never on the oblique look); `society` on a world without it is a 400 (`crates/tektomancer-server/src/overview/routes.rs:49`, `crates/tektomancer-server/src/overview.rs:112`). `Overview::png` checks the `pngs` cache (key quality, style, society), then serialises renders behind `render` (`crates/tektomancer-server/src/overview.rs:330`). `render` calls `tektomancer_midzoom::export::export_overview` with `SocietyMode::On` or `Off` into a temp scratch directory, reads the file back and drops the directory (`crates/tektomancer-server/src/overview.rs:228`).
2. `/v1/tiles/overview/{z}/{x}/{y}` (`crates/tektomancer-server/src/overview/routes.rs:69`):
   - Checks the `tiles` cache.
   - The tile key is `(z, x, y, format, oblique, labelled, society)`; `?labels=0` leaves names off, and the oblique pyramid never carries labels (`crates/tektomancer-server/src/overview/options.rs:71`, `crates/tektomancer-server/src/overview/routes.rs:62`).
   - On a miss, `base` decodes the `tile_base_px` (default 4096) Atlas or AtlasOblique PNG once per `(oblique, society)` and keeps it (at most three live, since oblique never carries society) (`crates/tektomancer-server/src/overview.rs:154`).
   - `tiles::cut` cuts the tile, `Labeler::draw_rgba` draws the gazetteer's names when the world has them, and the tile is PNG- or WebP-encoded (`crates/tektomancer-server/src/overview.rs:188`, `crates/tektomancer-server/src/overview.rs:246`).
3. `/v1/tiles/relief/{z}/{x}/{y}.webp` (`crates/tektomancer-server/src/overview/routes.rs:107`): `Relief::tile` checks the cache, then calls `tektomancer_midzoom::render_tile` for levels past the overview's native zoom and encodes WebP (`crates/tektomancer-server/src/relief.rs:144`, `crates/tektomancer-midzoom/src/tile.rs:54`); with `labels` on (the default, `?labels=0` off) it draws the gazetteer's names via `tektomancer_midzoom::labels::draw_tile` (`crates/tektomancer-server/src/relief.rs:147`). Relief exists only for manifests with fine recipe ≥ 5 (`crates/tektomancer-server/src/relief.rs:67`).

### 8. Contract, settlement and NPC requests

1. `/v1/cell/{gx}/{gy}` and `/v1/point` read from three caches (`crates/tektomancer-server/src/query.rs:237`, `crates/tektomancer-server/src/query.rs:293`):
   - the decoded area (`crates/tektomancer-server/src/query.rs:153`)
   - the derived coast/river/lake layer, which loads the 3 × 3 neighbourhood on a miss (`:178`)
   - the fine window (`:207`)
   - The society raster values are added on top.
2. `/v1/area/{ax}/{ay}/cells` takes an `area_builds` semaphore permit (default 2) before building and encoding 262,144 samples. It is not cached (`crates/tektomancer-server/src/routes.rs:247`, `crates/tektomancer-server/src/query.rs:249`).
3. Settlement routes read `files`, `society` and `World::plan` (`crates/tektomancer-server/src/people.rs:52`, `crates/tektomancer-server/src/people.rs:88`).
   - `/settlements/{id}/npcs` returns stored notables only (`crates/tektomancer-server/src/people.rs:104`).
   - `/v1/npc/{id}` resolves a stored notable by id first. Otherwise it rebuilds the settlement's `Generator` from profile, buildings (plan or mix) and slots, and expands one commoner (`crates/tektomancer-server/src/npcs/mod.rs:166`, `crates/tektomancer-server/src/npcs/page.rs:87`).
   - `/v1/npcs` and `/buildings/{building}/residents|workers` page through regenerated rosters (`crates/tektomancer-server/src/npcs/page.rs:134`).
   - `/v1/gazetteer` filters the stored `society/gazetteer.json` by `kind`, `bbox` and `min_rank` and adds the settlements as points; a world settled before the gazetteer existed answers 404 (`crates/tektomancer-server/src/gazetteer.rs:52`).
   - `/v1/realms` lists `realms.json` (sorted by id, capped at `MAX_LISTED`) with the politics headline from `society.json` when present; `/v1/realms/{id}` adds borders, relations, events and reigns (`crates/tektomancer-server/src/realms.rs:87`, `crates/tektomancer-server/src/realms.rs:96`).
   - `POST /v1/npc/generate` builds one NPC from optional job, office, rank and ancestry with `tektomancer_npc::generate_one` over the world seed and the body; nothing is stored (`crates/tektomancer-server/src/npc.rs:212`, `crates/tektomancer-npc/src/lib.rs:42`).
   - NPC bodies pass through the optional sheet mapping (`crates/tektomancer-server/src/state.rs:150`).

### 9. Dungeons

1. `/v1/tactical/dungeon[.png|/scene]` chooses a seed from `?seed` or from `site_seed(world seed, gx, gy, kind)` and calls `tektomancer_dungeon::generate` per request (`crates/tektomancer-server/src/tactical/dungeon.rs:76`, `crates/tektomancer-dungeon/src/lib.rs:227`, `crates/tektomancer-dungeon/src/lib.rs:239`).
2. The PNG uses a `RenderKey` with `Anchor::Name`, so the image goes through the `pngs` and `renders` caches. The level itself is regenerated on every request (`crates/tektomancer-server/src/tactical/dungeon.rs:158`).
3. The CLI `tektomancer dungeon` writes layout, rules, meta and scene JSON files (`crates/tektomancer-cli/src/dungeon.rs:94`).

### 10. Tactical bake (`POST /v1/tactical/bake`)

1. `submit` reads the JSON body (limit `max_body_bytes`, `Content-Type: application/json` required) and parses a `BakeRequest` (`crates/tektomancer-server/src/tactical/bake_routes.rs:45`). `Baker::submit` derives a content-addressed job id, so re-posting the same body returns the same job; it answers 501 when `--bake-workers 0`, 503 `busy` when `QUEUE_JOBS` = 8 jobs wait (`crates/tektomancer-server/src/tactical/bake.rs:37`, `crates/tektomancer-server/src/tactical/bake.rs:37`).
2. The worker splices the client's edited cell into its apron block (`crates/tektomancer-server/src/tactical/splice.rs:1`) and renders it in its own lane, reading and writing none of the shared caches; an unedited layout bakes to the cell route's tiles byte for byte (`crates/tektomancer-server/src/tactical/bake.rs:303`, `crates/tektomancer-server/src/tactical/bake_render.rs:1`).
3. Finished tile sets wait in a byte-budgeted store (`--bake-result-mib`) until `DELETE /v1/tactical/bake/{id}` or eviction of the oldest set; nothing reaches disk (`crates/tektomancer-server/src/tactical/bake_store.rs:1`). `GET .../bake/{id}` returns `BakeStatus`; `GET .../tiles/{z}/{x}/{y}` returns one tile with a strong `ETag` and `Cache-Control: no-store` (`crates/tektomancer-server/src/tactical/bake_routes.rs:79`, `crates/tektomancer-server/src/tactical/bake_routes.rs:99`).

### 11. Viewer

1. `App` routes by URL hash to World, Area, Tactical, Cell and Editor views (`apps/viewer/src/App.tsx:22`).
2. `TektomancerClient` builds `/v1/...` URLs against a base held in `localStorage`. Images are fetched with `fetch` and keep `x-tektomancer-cache` (`apps/viewer/src/api/client.ts:175`, `apps/viewer/src/api/client.ts:218`, `apps/viewer/src/config.ts:9`).
3. The World view stacks Leaflet tile layers: overview tiles, upscaled as a backdrop, with relief tiles past native zoom on top (`apps/viewer/src/views/WorldView.tsx:54`, `apps/viewer/src/views/WorldView.tsx:64`).
4. The Cell view fetches the block JSON, the scene and the image, and fires prefetch (`apps/viewer/src/views/TacticalCellView.tsx:135`, `apps/viewer/src/views/BlockView.tsx:48`).

### 12. Art library (offline)

1. `tools/art-gen` (Node scripts) produces raw images; `safety.mjs` plans the worst-case spend against `--max-spend` / `--max-images` before any POST and reconciles a POST whose reply was lost so a dropped connection does not bill twice (`tools/art-gen/safety.mjs:1`, `tools/art-gen/generate.mjs:19`).
2. `tektomancer tactical import` runs `tektomancer_art_import::import`, which cuts out, mattes, fits and grades the images and writes `catalog.json` plus images (`crates/tektomancer-cli/src/tactical_import.rs:1`, `crates/tektomancer-art-import/src/lib.rs:96`).
3. The server loads a `top:…:bottom` library stack at start (`crates/tektomancer-server/src/main.rs:44`, `crates/tektomancer-tactical/src/library_stack.rs:95`).

## State

| Store | Owner (site) | Key | Bound | Mutated by |
|---|---|---|---|---|
| World directory files | offline CLI | path | disk | `tektomancer generate`, `tektomancer settle`, `tektomancer society build` only. The server never writes it. |
| `World.areas` | `crates/tektomancer/src/world.rs:23` | area | unbounded `OnceLock` per area, never evicted | First `World::area` call. `WorldSource::cell` uses it (`crates/tektomancer-refine/src/world_source.rs:236`). |
| `WorldSource.index` / `fine` | `crates/tektomancer-refine/src/world_source.rs:52` | area / fine node | index unbounded; fine cleared at 2²¹ entries (`:15`) | refine and people reads |
| `WorldQuery.areas` / `derived` / `windows` | `crates/tektomancer-server/src/query.rs:58` | `AreaCoord` | 1 GiB / 256 MiB / 512 MiB `ByteLru` (`:36`) | contract routes |
| `SocietyCells` | `crates/tektomancer-server/src/society_cells.rs:25` | global cell | 8 bytes per cell, decoded at start | never |
| `tektomancer_people::World` files, society, notables | `crates/tektomancer-people/src/people.rs:29` | settlement / `NpcId` | read once at start | never |
| `World.plans` | `crates/tektomancer-people/src/plans.rs:161` | settlement id | 64 entries and 768 MiB with the draws' reservations (`plan_bytes`: square grid plus twice the JSON; `plan_estimate` reserved before a draw), LRU by tick, newest always kept | `plan`, `warm_plans`, town overlay |
| `SocietyOverlays` roads/land use/channels | `crates/tektomancer-blocks/src/society/mod.rs:91` | — | built at start; `ChannelCache` filled on use | ways overlay |
| `Pipeline.cache` | `crates/tektomancer-blocks/src/pipeline.rs:70` | `CellKey` | 256 refined blocks, LRU | `refined` |
| `RefineBlocks.composed` / `demos` | `crates/tektomancer-server/src/tactical/refine_blocks.rs:33` | `BlockRequest` / anchor | 256 MiB `ByteLru` / 16 anchors | `block`, `demo` |
| `Tactical.renders` / `pyramids` | `crates/tektomancer-server/src/tactical/mod.rs:168` | `RenderKey` | 768 MiB / 1 GiB (`:80`) | `raw`, `pyramid` |
| `Tactical.pngs` / `tiles` / `bodies` | `crates/tektomancer-server/src/tactical/mod.rs:170` | `RenderKey`, tile key, `BodyKey` | 256 MiB each | `png`, `tile`, `world_body` |
| `Lanes` (request, prefetch, encode mutexes, in-flight set) | `crates/tektomancer-server/src/tactical/raw.rs:41` | `RenderKey` | one render per lane, one encode | `raw`, `encode_slot` |
| Prefetch `Queue` | `crates/tektomancer-server/src/tactical/prefetch.rs:89` | `(BlockRequest, ppsq)` | 64 jobs | `submit`, workers |
| `Baker` job table and result store | `crates/tektomancer-server/src/tactical/bake.rs:114` | content-addressed job id | `QUEUE_JOBS` = 8 waiting, one rendering; finished tile sets within `--bake-result-mib` (oldest finished evicted first) | `submit`, the bake worker, `DELETE` |
| `Overview.pngs` / `tiles` / `base` | `crates/tektomancer-server/src/overview/options.rs:77` | quality+style+society / zxy+format+oblique+labelled+society / (oblique, society) | `cache_bytes` each; `base` holds up to three decoded pyramids | `png`, `tile`, `base` |
| `Relief.tiles`; `ReliefWorld` contexts | `crates/tektomancer-server/src/relief.rs:38`, `crates/tektomancer-midzoom/src/world.rs:21` | zxy+labelled | 128 MiB `ByteLru` | `tile` |
| `area_builds` semaphore | `crates/tektomancer-server/src/lib.rs:191` | — | 2 permits | `/area/.../cells` |
| Connection semaphore | `crates/tektomancer-server/src/serve.rs:47` | — | 32 connections | accept loop |
| Viewer component state | React `useState` / `useAsync` (`apps/viewer/src/hooks.ts:72`) | — | per view | user actions; responses |
| Viewer API base | `localStorage` (`apps/viewer/src/config.ts:13`) | one key | — | `saveApiBase` |

- Every `ByteLru` evicts least recently used entries by tick and refuses to hold a single value larger than its capacity (`crates/tektomancer-server/src/cache.rs:17`).
- Only raw renders are single-flight (`crates/tektomancer-server/src/tactical/raw.rs:86`). Concurrent misses on any other cache compute the value twice and both insert.
- Server-state vs UI state on the client: the viewer has no client data store library. Server data lives in per-view React state, and browser HTTP revalidation uses the server's `ETag` with `Cache-Control: no-cache` (`crates/tektomancer-server/src/routes.rs:166`).

## Side-effect boundaries

| Boundary | Site | Isolation |
|---|---|---|
| Generation writes | `WorldOutput` create-new layers under a scratch directory, then manifest rename (`crates/tektomancer-gen/src/orchestrator/publication.rs:46`, `crates/tektomancer-gen/src/orchestrator/publication.rs:95`) | all writes go through `WorldOutput`; I/O counted by `FinalWrites` (`crates/tektomancer-gen/src/orchestrator.rs:167`) |
| Fine source staging | `SourceStage` (`crates/tektomancer-gen/src/orchestrator/fine_delivery.rs:49`) | private directory beside the output |
| Settle writes | `std::fs::write` per file (`crates/tektomancer-settle/src/lib.rs:180`) | none beyond encode-before-write |
| Society build writes | `write_json`, `files::write` (`crates/tektomancer-society/src/output.rs:20`, `crates/tektomancer-people/src/files.rs:80`) | none |
| Server world reads | `World::load`, `read_area`, the fine reader behind a `Mutex` (`crates/tektomancer-server/src/query.rs:57`) | read-only |
| Server temp files | overview render scratch under `std::env::temp_dir()` (`crates/tektomancer-server/src/overview.rs:339`) | unique create-dir names; removed on drop |
| Server network | axum on hyper http1 with header timeout and connection cap (`crates/tektomancer-server/src/serve.rs:41`); CORS limited to localhost origins (`crates/tektomancer-server/src/routes.rs:108`) | — |
| Server logging | `eprintln!` per tactical request, bake request and prefetch job (`crates/tektomancer-server/src/tactical/routes.rs:147`, `crates/tektomancer-server/src/tactical/prefetch.rs:227`, `crates/tektomancer-server/src/tactical/bake_routes.rs:68`) | stderr only |
| Container healthcheck | `tektomancer-server --probe` opens a loopback TCP connection, sends `GET /v1/health` and exits 0 on `200` (`crates/tektomancer-server/src/probe.rs:1`, `crates/tektomancer-server/src/main.rs:131`) | std-only, no async runtime; serves nothing |
| CPU work off the async runtime | every handler body runs in `spawn_blocking` (`crates/tektomancer-server/src/routes.rs:148`); prefetch on its own OS threads (`crates/tektomancer-server/src/tactical/prefetch.rs:179`) | — |

There are no outbound network calls (the `--probe` check and the offline art-gen client talk to loopback only), databases or message queues anywhere in the pipeline. The viewer's only I/O is `fetch` to the configured API base plus `localStorage`.

## Failure paths

- **Generate.** Admission failure happens before `WorldOutput::begin` and leaves the output untouched (`crates/tektomancer-gen/src/orchestrator.rs:166`). Any later error leaves a partial directory without `world.json`, and a rerun needs a fresh path (`crates/tektomancer-gen/src/orchestrator/publication.rs:120`). Rejected fine candidates are deleted; after the last attempt, a `Validation` error carries the last gate message (`crates/tektomancer-gen/src/orchestrator/fine_delivery.rs:312`).
- **Settle.**
  - Encoding fails before any write, so a refused allocation leaves `society/` unchanged.
  - An I/O error partway through the write loop leaves a mix of new and old files (`crates/tektomancer-settle/src/lib.rs:156`).
  - Settle does not check whether `society build` outputs exist. After a re-settle, stale `society.json` and `notables.json` stay on disk.
- **Society build.**
  - A planner thread panic becomes `PeopleError::World` (`crates/tektomancer-people/src/build.rs:164`).
  - A refused town plan falls back to mix buildings (`crates/tektomancer-people/src/town.rs:126`).
  - `society.json` is written before `notables.json`. A failure between the two leaves a new society beside old notables (`crates/tektomancer-people/src/build.rs:49`).
- **Server start.** Admission, sheet mapping, world load, library validation, overlays and relief errors all abort startup with exit code 1 (`crates/tektomancer-server/src/lib.rs:209`, `crates/tektomancer-server/src/main.rs:150`). A world without `society/settlements.json` starts with `people = None`, and settlement and NPC routes then answer 404 (`crates/tektomancer-server/src/people.rs:30`). `warm_plans` ignores failures (`crates/tektomancer-people/src/people.rs:58`).
- **Request.**
  - Handler errors map to status codes in `ServerError::classify` (`crates/tektomancer-server/src/error.rs:123`): open sea → 404 `no_block`, bad window → 400, the `PendingBlocks` "not yet" source → 501, oversize → 413, invalid layout → 422, an unsatisfiable `npc/generate` body → 422 `unsatisfiable`, a full bake queue → 503 `busy`, baking turned off → 501 `not_implemented`, everything else → 500 (`crates/tektomancer-server/src/error.rs:136`, `crates/tektomancer-server/src/error.rs:152`, `crates/tektomancer-server/src/error.rs:153`).
  - A panic inside `spawn_blocking` becomes a 500 `internal` (`crates/tektomancer-server/src/routes.rs:133`).
  - A poisoned cache mutex becomes a 500 (`crates/tektomancer-server/src/error.rs:252`). Gates and flights ignore poisoning (`relock`, `crates/tektomancer-server/src/flight.rs:123`), and a flight whose build panicked passes its key to one of the waiters (`Flights::run`, `crates/tektomancer-server/src/flight.rs:181`).
  - A client disconnect does not cancel a running blocking closure. Its result is still inserted into the cache.
- **Connections.** A slow request head times out and closes only that connection. At the connection cap, further clients wait (`crates/tektomancer-server/src/serve.rs:47`, `crates/tektomancer-server/src/serve.rs:65`).
- **Prefetch.**
  - Job errors, including open sea, are logged and dropped (`crates/tektomancer-server/src/tactical/prefetch.rs:267`).
  - A full queue or zero workers reports `Dropped`.
  - Workers exit when the `Prefetcher` drops or the `AppState` is gone (`crates/tektomancer-server/src/tactical/prefetch.rs:214`, `crates/tektomancer-server/src/tactical/prefetch.rs:219`).
  - A worker thread spawn failure is a 500 on the submitting request (`crates/tektomancer-server/src/tactical/prefetch.rs:180`).
- **Bake.**
  - A repeat of a known body returns the known job; a job that does not fit the result budget fails with `resource_limit`, and a deleted or evicted job answers 404 (`crates/tektomancer-server/src/tactical/bake_store.rs:1`, `crates/tektomancer-server/src/tactical/bake.rs:172`).
  - A worker thread spawn failure is a 500 on the submitting request (`crates/tektomancer-server/src/tactical/bake.rs:219`).
- **Relief.** A world without formed fine terrain returns 404. A midzoom `ResourceLimit` returns 500 `resource_limit` (`crates/tektomancer-server/src/relief.rs:51`, `crates/tektomancer-server/src/relief.rs:135`).
- **Viewer.** Effects abort in-flight fetches with `AbortController` on cell change or unmount. A prefetch failure only sets a status string (`apps/viewer/src/views/BlockView.tsx:56`).

Coverage note: the internals of `tektomancer_town::generate`, `tektomancer_refine::refine` layers, the `tektomancer_tactical` compositor passes and `tektomancer_midzoom` refinement were traced only at their entry points (shallow).
