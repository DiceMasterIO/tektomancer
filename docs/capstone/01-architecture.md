---
generated_at_commit: aa6fb7e88970
generated_date: 2026-11-14
capstone_version: 7.0.1
content_hash: 56a1a302dbf2
paths_covered:
  - ":(top)Cargo.toml"
  - ":(top)Dockerfile"
  - ":(top)crates/*/Cargo.toml"
  - ":(top)crates/*/src/lib.rs"
  - ":(top)crates/tektomancer-cli/src/**"
  - ":(top)crates/tektomancer-server/src/**"
  - ":(top)crates/tektomancer-settle/src/main.rs"
  - ":(top)crates/tektomancer-town/src/main.rs"
  - ":(top)crates/tektomancer-refine/src/bin/**"
  - ":(top)crates/tektomancer-midzoom/src/bin/**"
  - ":(top)crates/tektomancer-blocks/src/**"
  - ":(top)crates/tektomancer-people/src/build.rs"
  - ":(top)apps/viewer/**"
  - ":(top)tools/**"
  - ":(top)crates/tektomancer-settle/src/pipeline.rs"
  - ":(top)crates/tektomancer-refine/src/block.rs"
  - ":(top)crates/tektomancer/src/world.rs"
  - ":(top)deny.toml"
  - ":(top).github/workflows/ci.yml"
  - ":(top)contract-kit/**"
  - ":(top).github/workflows/release.yml"
  - ":(top).github/workflows/pages.yml"
  - ":(top)site/**"
  - ":(top)tools/*.sh"
  - ":(top)tools/art-gen/safety.mjs"
  - ":(top)apps/viewer/licence-policy.json"
  - ":(top)apps/viewer/scripts/**"
---

# Architecture

The workspace is 23 Rust crates under `crates/` (`Cargo.toml:2` globs `crates/*`), one TypeScript app `apps/viewer/`, Node tooling `tools/art-gen/`, the Node contract-kit replay checker `contract-kit/check.mjs` (`contract-kit/check.mjs:1`), shell release scripts in `tools/` (`tools/release.sh:1`) and two offline Python table generators in `tools/`. The root package `tektomancer-workspace-tests` has no library or binary of its own and hosts the workspace integration tests in `tests/` (`Cargo.toml:76`, `Cargo.toml:104`).

## Layers

Tiers are derived from each crate's `[dependencies]` (dev-dependencies excluded) and cross-checked against the `tektomancer_*::` paths actually used in each `src/`; the two agree for every crate. A crate depends only on crates in lower tiers.

| Tier | Crate | Directory | Workspace dependencies (normal) | Responsibility |
|---|---|---|---|---|
| 0 | tektomancer-core | `crates/tektomancer-core/` | none (`crates/tektomancer-core/Cargo.toml:10`) | Shared types, keyed PRNG, the only world byte codec (`crates/tektomancer-core/src/lib.rs:1`); the climate-to-biome rules every layer shares, `biome` (tree and snow lines, evaporation demand, rock exposure, aspect; `crates/tektomancer-core/src/biome/mod.rs`) |
| 0 | tektomancer-ids | `crates/tektomancer-ids/` | none (`crates/tektomancer-ids/Cargo.toml:10`) | The shared foundation of the product layers: ids, canonical enums, stable hashes and the keyed generator, portable math and plane geometry (`crates/tektomancer-ids/src/lib.rs:1`) |
| 1 | tektomancer-names | `crates/tektomancer-names/` | tektomancer-ids (`crates/tektomancer-names/Cargo.toml:10`) | Phonotactic naming languages (`crates/tektomancer-names/src/lib.rs:1`) |
| 1 | tektomancer-society | `crates/tektomancer-society/` | tektomancer-ids (`crates/tektomancer-society/Cargo.toml:10`) | Realm politics, economy, factions, history, campaign hooks (`crates/tektomancer-society/src/lib.rs:3`) |
| 1 | tektomancer-tactical | `crates/tektomancer-tactical/` | tektomancer-ids (`crates/tektomancer-tactical/Cargo.toml:10`) | Asset catalogue, validator, placeholder library, `TacticalLayout`, compositor (`crates/tektomancer-tactical/src/lib.rs:1`) |
| 1 | tektomancer-wfc | `crates/tektomancer-wfc/` | tektomancer-ids (`crates/tektomancer-wfc/Cargo.toml:10`) | Generic deterministic wave-function collapse (`crates/tektomancer-wfc/src/lib.rs:1`) |
| 1 | tektomancer-gen | `crates/tektomancer-gen/` | tektomancer-core (`crates/tektomancer-gen/Cargo.toml:11`) | Continent, area, formation, hydrology stages; orchestrator is the only disk caller (`crates/tektomancer-gen/src/lib.rs:1`, `crates/tektomancer-gen/src/lib.rs:4`) |
| 1 | tektomancer-render | `crates/tektomancer-render/` | tektomancer-core (`crates/tektomancer-render/Cargo.toml:11`) | PNG/JSON export of stored worlds; never depends on `tektomancer-gen` (`crates/tektomancer-render/src/lib.rs:1`) |
| 2 | tektomancer-npc | `crates/tektomancer-npc/` | tektomancer-ids, tektomancer-names (`crates/tektomancer-npc/Cargo.toml:11`) | NPC populations with jobs, personalities, SRD 5.1 sheets (`crates/tektomancer-npc/src/lib.rs:1`) |
| 2 | tektomancer-scene | `crates/tektomancer-scene/` | tektomancer-ids, tektomancer-tactical (`crates/tektomancer-scene/Cargo.toml:12`) | SRD movement/sight/cover/light scene from a `TacticalLayout` (`crates/tektomancer-scene/src/lib.rs:1`) |
| 2 | tektomancer | `crates/tektomancer/` | tektomancer-core, tektomancer-gen, tektomancer-render (`crates/tektomancer/Cargo.toml:11`) | Public world facade: generation, `World` load/query, exports (`crates/tektomancer/src/lib.rs:1`) |
| 2 | tektomancer-art-import | `crates/tektomancer-art-import/` | tektomancer-tactical (`crates/tektomancer-art-import/Cargo.toml:11`) | Raw AI images to a valid tactical asset library (`crates/tektomancer-art-import/src/lib.rs:1`) |
| 3 | tektomancer-dungeon | `crates/tektomancer-dungeon/` | tektomancer-ids, tektomancer-scene, tektomancer-tactical (`crates/tektomancer-dungeon/Cargo.toml:12`) | Dungeon and cave battle maps (`crates/tektomancer-dungeon/src/lib.rs:1`) |
| 3 | tektomancer-fields | `crates/tektomancer-fields/` | tektomancer-ids, tektomancer-scene, tektomancer-tactical (`crates/tektomancer-fields/Cargo.toml:13`) | 5-ft land use around settlements (`crates/tektomancer-fields/src/lib.rs:1`) |
| 3 | tektomancer-ways | `crates/tektomancer-ways/` | tektomancer-ids, tektomancer-scene, tektomancer-tactical (`crates/tektomancer-ways/Cargo.toml:12`) | 5-ft roads, verges, bridges, fords, ferries (`crates/tektomancer-ways/src/lib.rs:1`) |
| 3 | tektomancer-town | `crates/tektomancer-town/` | tektomancer-ids, tektomancer-scene, tektomancer-tactical, tektomancer-wfc (`crates/tektomancer-town/Cargo.toml:19`) | Town street/plot plans and 5-ft building blocks (`crates/tektomancer-town/src/lib.rs:1`) |
| 3 | tektomancer-refine | `crates/tektomancer-refine/` | tektomancer, tektomancer-core, tektomancer-ids, tektomancer-wfc, tektomancer-scene, tektomancer-tactical (`crates/tektomancer-refine/Cargo.toml:15`) | One 100 m world cell as a 64 × 64 block of 5-ft squares (`crates/tektomancer-refine/src/lib.rs:1`) |
| 3 | tektomancer-settle | `crates/tektomancer-settle/` | tektomancer, tektomancer-core, tektomancer-render, tektomancer-ids, tektomancer-names (`crates/tektomancer-settle/Cargo.toml:12`) | Settlements, roads, realms, names, gazetteer; writes `<world>/society/` (`crates/tektomancer-settle/src/lib.rs:1`) |
| 4 | tektomancer-people | `crates/tektomancer-people/` | tektomancer, tektomancer-core, tektomancer-ids, tektomancer-names, tektomancer-npc, tektomancer-refine, tektomancer-settle, tektomancer-society, tektomancer-town (`crates/tektomancer-people/Cargo.toml:11`) | Town plans on world terrain, society, stored notables (`crates/tektomancer-people/src/lib.rs:1`) |
| 5 | tektomancer-blocks | `crates/tektomancer-blocks/` | tektomancer, tektomancer-refine, tektomancer-scene, tektomancer-tactical, tektomancer-ways, tektomancer-fields, tektomancer-town, tektomancer-ids, tektomancer-people, tektomancer-settle (`crates/tektomancer-blocks/Cargo.toml:11`) | World-derived tactical blocks: refine + ways/fields/town overlays (`crates/tektomancer-blocks/src/lib.rs:1`) |
| 6 | tektomancer-midzoom | `crates/tektomancer-midzoom/` | tektomancer, tektomancer-blocks, tektomancer-core, tektomancer-fields, tektomancer-ids, tektomancer-people, tektomancer-refine, tektomancer-render, tektomancer-settle, tektomancer-town, tektomancer-ways (`crates/tektomancer-midzoom/Cargo.toml:15`) | On-demand ~10 m relief refinement and tiles (`crates/tektomancer-midzoom/src/lib.rs:1`) |
| 7 | tektomancer-cli | `crates/tektomancer-cli/` | tektomancer, tektomancer-midzoom, tektomancer-people, tektomancer-settle, tektomancer-tactical, tektomancer-dungeon, tektomancer-scene, tektomancer-art-import (`crates/tektomancer-cli/Cargo.toml:15`) | The `tektomancer` binary (`crates/tektomancer-cli/Cargo.toml:11`) |
| 7 | tektomancer-server | `crates/tektomancer-server/` | tektomancer, tektomancer-core, tektomancer-npc, tektomancer-blocks, tektomancer-dungeon, tektomancer-ids, tektomancer-people, tektomancer-midzoom, tektomancer-refine, tektomancer-scene, tektomancer-settle, tektomancer-society, tektomancer-tactical, tektomancer-town (`crates/tektomancer-server/Cargo.toml:18`) | World-query contract and HTTP service (`crates/tektomancer-server/src/lib.rs:1`) |

Dev-only workspace edges (tests and examples, not production): tektomancer-blocks → tektomancer-core (`crates/tektomancer-blocks/Cargo.toml`), tektomancer-midzoom → tektomancer-scene, tektomancer-tactical (`crates/tektomancer-midzoom/Cargo.toml`). The root test package dev-depends on tektomancer, tektomancer-core, tektomancer-midzoom, tektomancer-people, tektomancer-refine, tektomancer-server, tektomancer-settle (`Cargo.toml`).

Feature `schema` (optional `schemars` derives) exists on tektomancer-ids, tektomancer-names, tektomancer-settle, tektomancer-society, tektomancer-town; tektomancer-server enables it on tektomancer-settle, tektomancer-society and tektomancer-town (`crates/tektomancer-server/Cargo.toml:28`, `crates/tektomancer-settle/Cargo.toml:27`).

Two dependency stacks meet at tier 3:

- World stack: `tektomancer-core` → `tektomancer-gen`/`tektomancer-render` → `tektomancer` → (`tektomancer-refine`, `tektomancer-settle`) → `tektomancer-people` → `tektomancer-blocks` → `tektomancer-midzoom`.
- Tactical stack: `tektomancer-ids` → `tektomancer-tactical` → `tektomancer-scene` → (`tektomancer-ways`, `tektomancer-fields`, `tektomancer-dungeon`, `tektomancer-town` with `tektomancer-wfc`) → joined into the world stack by `tektomancer-refine` (tier 3) and `tektomancer-blocks` (tier 5).
- Naming/people stack: `tektomancer-ids` → `tektomancer-names` → `tektomancer-npc`, and `tektomancer-ids` → `tektomancer-society`; `tektomancer-people` consumes both.

Out-of-workspace parts:

| Part | Directory | Depends on | Direction |
|---|---|---|---|
| apps/viewer | `apps/viewer/` | `tektomancer-server` over HTTP; ts-rs bindings at `bindings/ts/tektomancer/` through the `@tektomancer` alias (`apps/viewer/vite.config.ts:8`, `apps/viewer/vite.config.ts:14`) | No Rust crate depends on it |
| tools/art-gen | `tools/art-gen/` | A local Slopify HTTP server (`tools/art-gen/options.mjs:11`); writes a folder plus `import.toml` that `tektomancer tactical import` reads (`tools/art-gen/manifest.mjs:82`) | Consumed by tektomancer-art-import via the CLI only as files |
| tools/*.py | `tools/generate_spectral_tables.py`, `tools/generate_water_forcing_tables.py` | none | Offline generators; the spectral one writes `crates/tektomancer-gen/src/spectral_tables.rs` (`tools/generate_spectral_tables.py:6`); the water one writes the path given as `argv[1]` (`tools/generate_water_forcing_tables.py:70`) |

## Module boundaries

Boundaries are enforced only by Cargo manifests (a crate can name only its declared dependencies). No dependency-rule checker exists: CI runs tests, MSRV check, fmt, clippy and cargo-deny (`.github/workflows/ci.yml:17`, `.github/workflows/ci.yml:27`, `.github/workflows/ci.yml:37`, `.github/workflows/ci.yml:39`), and `deny.toml` bans no workspace edges (`deny.toml:9`). Workspace lints deny `unsafe_code`, `missing_docs`, `unwrap_used`, `expect_used` in every crate (`Cargo.toml:50`, `Cargo.toml:56`).

| Module | Public surface | May not import / not imported by |
|---|---|---|
| tektomancer-core | Modules `cell`, `config`, `continent`, `coords`, `error`, `fixed`, `formats`, `hydrology`, `objects`, `playa`, `rng`, `terrain`, `water`; re-exports codecs `encode_cells`/`decode_cells`, `TerrainFileReader`, rng `derive`/`rng`/`SeedKey` (`crates/tektomancer-core/src/lib.rs:6`, `crates/tektomancer-core/src/lib.rs:33`, `crates/tektomancer-core/src/lib.rs:54`) | Imports no workspace crate. Imported by tektomancer-gen, tektomancer-render, tektomancer, tektomancer-refine, tektomancer-settle, tektomancer-people, tektomancer-midzoom, tektomancer-server |
| tektomancer-ids | `biome`, `cover`, `function`, `hash`, `ids`, `land_use`, `plane`, `pmath`, `road`, `settlement`, `u64_str`; `BuildingId`, `NpcId`, `RealmId`, `SettlementId`, the canonical enums, `SplitMix64`, `digest`/`hash`/`subseed` (`crates/tektomancer-ids/src/lib.rs:22`, `crates/tektomancer-ids/src/lib.rs:38`) | Imports no workspace crate |
| tektomancer-names | `Language`, `Preset`, `Tongue`, `place_name`, `person_name`, `given_name`, `NameScope` (`crates/tektomancer-names/src/lib.rs:46`) | Imports no workspace crate |
| tektomancer-society | `simulate_society(seed, &WorldSettlements) -> Society` (`crates/tektomancer-society/src/lib.rs:141`); `Society`, `SettlementSociety`, `RealmSociety`, `FORMAT_VERSION` (`crates/tektomancer-society/src/lib.rs:56`) | Imports no workspace crate; it reads settlement data through its own `input::WorldSettlements` rather than tektomancer-settle types (`crates/tektomancer-society/src/lib.rs:53`) |
| tektomancer-tactical | `Catalog`, `Library`, `TacticalLayout`, `render`/`render_with`/`render_region_tinted`, `WorldTint`, `Issue`/`Rule`/`Thresholds` (`crates/tektomancer-tactical/src/lib.rs:22`) | Imports no workspace crate; it knows nothing of worlds |
| tektomancer-wfc | `solve`, `Problem`, `Solution`, `Rules`, `TileSet`, `violations` (`crates/tektomancer-wfc/src/lib.rs:21`) | Imports no workspace crate |
| tektomancer-gen | `area`, `continent`, `formation`, `hydrology`, `noise`, `orchestrator`, `spectral`, `spectral_composition`; root `generate_world`, `generate_world_with_limits`, `GenError`, `HydrologyLimits` (`crates/tektomancer-gen/src/lib.rs:18`, `crates/tektomancer-gen/src/lib.rs:27`) | Imports only tektomancer-core. Imported only by `tektomancer` |
| tektomancer-render | `carto`, `json`; Atlas/overview APIs, `ImageQuality`, `AreaImageScale`, the `BandOverlay` hook for painted bands (`crates/tektomancer-render/src/lib.rs:27`), `RenderError` (`crates/tektomancer-render/src/lib.rs:42`, `crates/tektomancer-render/src/lib.rs:42`) | Never imports tektomancer-gen (`crates/tektomancer-render/src/lib.rs:1`). Imported by `tektomancer`, tektomancer-midzoom and tektomancer-settle |
| tektomancer-npc | `Generator`, `generate_population`, `npc`, `commoner`, `Population`, `Sheet`, `Resident`, `generate_one`, `OneRequest` (`crates/tektomancer-npc/src/lib.rs:42`, `crates/tektomancer-npc/src/lib.rs:43`, `crates/tektomancer-npc/src/lib.rs:51`, `crates/tektomancer-npc/src/lib.rs:227`) | Imports only tektomancer-ids, tektomancer-names |
| tektomancer-scene | `build_scene`, `SceneIndex`, `RulesSidecar`, `scene_debug_png` (`crates/tektomancer-scene/src/lib.rs:30`, `crates/tektomancer-scene/src/lib.rs:47`) | Imports only tektomancer-tactical |
| tektomancer | `generate`, `generate_with_limits`, `generate_from_fine_source`, `generate_from_fine_recipe`, `export_area`, `export_area_with_scale`, `export_overview`, the `*_with_overlay` / `*_with_quality` / `*_with_look` exports (`crates/tektomancer/src/lib.rs:213`; `crates/tektomancer/src/export_quality.rs:58`, `crates/tektomancer/src/export_quality.rs:167`), `World`, `Area`, `MapStyle`, `ExportFormat` (`crates/tektomancer/src/lib.rs:104`, `crates/tektomancer/src/lib.rs:45`, `crates/tektomancer/src/lib.rs:87`, `crates/tektomancer/src/lib.rs:138`, `crates/tektomancer/src/lib.rs:213`) | Consumers are documented to depend on this crate only (`crates/tektomancer/src/lib.rs:1`); tektomancer-refine, tektomancer-settle, tektomancer-people, tektomancer-midzoom and tektomancer-server also import tektomancer-core directly |
| tektomancer-art-import | `import(&ImportOptions) -> Report` plus 20 public pipeline modules (`crates/tektomancer-art-import/src/lib.rs:24`, `crates/tektomancer-art-import/src/lib.rs:97`) | Imports only tektomancer-tactical. Imported only by tektomancer-cli |
| tektomancer-dungeon | `generate(&Params) -> Dungeon`, `site_seed`, `Kind` (`crates/tektomancer-dungeon/src/lib.rs:54`, `crates/tektomancer-dungeon/src/lib.rs:239`) | Imported by tektomancer-cli and tektomancer-server |
| tektomancer-fields | `fields_window`, `generate`, `FieldsWindow` (`crates/tektomancer-fields/src/lib.rs:44`) | Imported only by tektomancer-blocks and tektomancer-midzoom |
| tektomancer-ways | `apply_ways`, `WaysOutput`, `Sidecar` (`crates/tektomancer-ways/src/lib.rs:30`, `crates/tektomancer-ways/src/lib.rs:104`) | Imported only by tektomancer-blocks and tektomancer-midzoom |
| tektomancer-town | `generate`, `TownPlan`, `TownSite`, `TerrainInput`, `block` module (`crates/tektomancer-town/src/lib.rs:17`, `crates/tektomancer-town/src/lib.rs:30`) | Imports no world crate: plans take a `TownSite` and `TerrainInput` (`crates/tektomancer-town/src/lib.rs:3`) |
| tektomancer-refine | `refine`, `refine_block`, `refine_window`, `Block`, `Source`, `CellKey`, `WorldSource`, `MAX_WINDOW`, module `coastwet` (`crates/tektomancer-refine/src/lib.rs:26`, `crates/tektomancer-refine/src/lib.rs:64`, `crates/tektomancer-refine/src/lib.rs:97`) | Reads worlds through the `Source` trait; `WorldSource` adapts `tektomancer::World` |
| tektomancer-settle | `generate(world_dir, budget)`, `write`, `encode`, `run`, `Society`, `SOCIETY_DIR` (`crates/tektomancer-settle/src/lib.rs:61`, `crates/tektomancer-settle/src/lib.rs:61`, `crates/tektomancer-settle/src/lib.rs:208`) | Reads the stored world via `tektomancer::World::load` (`crates/tektomancer-settle/src/lib.rs:209`) |
| tektomancer-people | `build`, `compute`, `World`, `SocietyFiles`, `NotablesFile` (`crates/tektomancer-people/src/lib.rs:35`) | Reads `<world>/society/` written by tektomancer-settle (`crates/tektomancer-people/src/build.rs:62`) |
| tektomancer-blocks | `Pipeline`, `Composed`, `Overlays`, `SQUARES_PER_CELL`, modules `demo`, `overlays`, `pipeline`, `society` (`crates/tektomancer-blocks/src/lib.rs:26`, `crates/tektomancer-blocks/src/lib.rs:28`) | Imported by tektomancer-midzoom and tektomancer-server |
| tektomancer-midzoom | `ReliefWorld`, `Landscape`, `Pyramid`, `render_tile`, `render_window`, `refine_tile`, module `export` (`SocietyMode`, `export_area`, `export_overview`: society-aware PNG exports, `crates/tektomancer-midzoom/src/export.rs:68`, `crates/tektomancer-midzoom/src/export.rs:68`, `crates/tektomancer-midzoom/src/export.rs:103`) (`crates/tektomancer-midzoom/src/lib.rs:46`, `crates/tektomancer-midzoom/src/lib.rs:51`, `crates/tektomancer-midzoom/src/lib.rs:61`) | Imported by tektomancer-server and tektomancer-cli |
| tektomancer-cli | No library; private subcommand modules `dungeon`, `generate`, `society`, `tactical`, `tactical_import` (`crates/tektomancer-cli/src/main.rs:18`) | Nothing imports it; it calls `tektomancer_midzoom::export` for society-aware overview and area PNGs (`crates/tektomancer-cli/src/main.rs:10`) |
| tektomancer-server | Library `router`, `AppState`, `ServerConfig`, `WorldQuery`, `CellSample`, `PointSample`, `CONTRACT_VERSION`, `BlockSource` plus 26 public modules, among them `gazetteer`, `realms`, `probe`, `versions` and `schema` (`crates/tektomancer-server/src/lib.rs:36`, `crates/tektomancer-server/src/lib.rs:47`) | Imported only by the root test package (`Cargo.toml:97`) |

Examples (shallow: not inventoried beyond names): `crates/tektomancer-fields/examples/`, `crates/tektomancer-gen/examples/`, `crates/tektomancer-names/examples/`, `crates/tektomancer-npc/examples/`, `crates/tektomancer-scene/examples/`, `crates/tektomancer-society/examples/`, `crates/tektomancer-ways/examples/`, `crates/tektomancer/examples/` (12 files).

## Entry points

| Process | Entry `file:line` | Commands / behaviour |
|---|---|---|
| `tektomancer` (crate tektomancer-cli) | `crates/tektomancer-cli/src/main.rs:414` | clap `Command` enum (`crates/tektomancer-cli/src/main.rs:34`), dispatched at `crates/tektomancer-cli/src/main.rs:416`–`crates/tektomancer-cli/src/main.rs:464` |
| `tektomancer generate` | `crates/tektomancer-cli/src/main.rs:36` → `run_generate` `crates/tektomancer-cli/src/generate.rs:45` | `--terrain fine` (default since recipe 9, `crates/tektomancer-cli/src/main.rs:53`) calls `generate_from_fine_recipe` (`crates/tektomancer-cli/src/generate.rs:95`) with recipe 9 unless `--recipe` says otherwise; `--terrain legacy` calls `tektomancer::generate` |
| `tektomancer preview` | `crates/tektomancer-cli/src/main.rs:77` → `run_preview` `crates/tektomancer-cli/src/main.rs:265` | Generates then writes an overview via `export_overview` (`--px`) or the society-aware `tektomancer_midzoom::export::export_overview` (`crates/tektomancer-cli/src/main.rs:297`, `crates/tektomancer-cli/src/main.rs:298`); `--society auto|off` (`crates/tektomancer-cli/src/main.rs:98`) |
| `tektomancer export` | `crates/tektomancer-cli/src/main.rs:105` → `run_export` `crates/tektomancer-cli/src/main.rs:317` | Overview or area as PNG/JSON; PNGs take `--society auto|off` (`crates/tektomancer-cli/src/main.rs:134`) and go through `tektomancer_midzoom::export` when the world has `society/` (`crates/tektomancer-cli/src/main.rs:386`). `--block` is kept only to refuse with a pointer to `tektomancer-refine render` and the tactical cell route (`crates/tektomancer-cli/src/main.rs:327`) |
| `tektomancer settle` | `crates/tektomancer-cli/src/main.rs:142` → `society::settle` `crates/tektomancer-cli/src/society.rs:28` | `tektomancer_settle::generate` writes `<world>/society/` |
| `tektomancer society build` | `crates/tektomancer-cli/src/main.rs:149` → `society::run` `crates/tektomancer-cli/src/society.rs:42` | `tektomancer_people::build` writes `society.json` and `notables.json` |
| `tektomancer tactical validate\|import\|placeholders\|render` | `crates/tektomancer-cli/src/main.rs:154` → `tactical::run` `crates/tektomancer-cli/src/tactical.rs:65` | Library validation, `tektomancer_art_import::import` (`crates/tektomancer-cli/src/tactical_import.rs:41`), placeholder library, layout render |
| `tektomancer dungeon` | `crates/tektomancer-cli/src/main.rs:160` → `dungeon::run` `crates/tektomancer-cli/src/dungeon.rs:82` | Layout JSON, optional rules/meta sidecars, scene JSON and PNG |
| `tektomancer-server` | `crates/tektomancer-server/src/main.rs:147` → `run` `crates/tektomancer-server/src/main.rs:79` | Tokio multi-thread runtime; `AppState::open` on the blocking pool, binds `--host` (default `127.0.0.1`) `--port` (default 8787), serves until Ctrl-C or, on Unix, SIGTERM (`crates/tektomancer-server/src/main.rs:87`, `crates/tektomancer-server/src/main.rs:105`, `crates/tektomancer-server/src/main.rs:112`). `--probe` skips serving and runs the std-only loopback `GET /v1/health` check for container healthchecks (`crates/tektomancer-server/src/main.rs:135`, `crates/tektomancer-server/src/probe.rs:1`); `--bake-workers` and `--bake-result-mib` size the bake lane |
| `tektomancer-settle` | `crates/tektomancer-settle/src/main.rs:56` | `generate --world` (`tektomancer_settle::generate`), `render --world --out` (`tektomancer_settle::render::render`) (`crates/tektomancer-settle/src/main.rs:59`, `crates/tektomancer-settle/src/main.rs:78`) |
| `tektomancer-town` | `crates/tektomancer-town/src/main.rs:260` → `run` `crates/tektomancer-town/src/main.rs:171` | `render`, `block`, `info`, `export` over the synthetic sample sites, not stored worlds (`crates/tektomancer-town/src/main.rs:1`, `crates/tektomancer-town/src/main.rs:24`) |
| `tektomancer-refine` | `crates/tektomancer-refine/src/bin/tektomancer-refine.rs:84` | `render`, `stats`, `coastwet`, `survey` over a stored world (`crates/tektomancer-refine/src/bin/tektomancer-refine.rs:19`, `crates/tektomancer-refine/src/bin/tektomancer-refine.rs:97`) |
| `tektomancer-midzoom` | `crates/tektomancer-midzoom/src/bin/tektomancer-midzoom.rs:41` | One relief crop or a timed `k × k` tile block from a stored world (`crates/tektomancer-midzoom/src/bin/tektomancer-midzoom.rs:74`) |
| `tools/art-gen/generate.mjs` | `main` `tools/art-gen/generate.mjs:93`, invoked at `tools/art-gen/generate.mjs:274` | Selects prompt-pack assets, submits Slopify batches (only with `--yes`), downloads images, writes `import.toml` (`tools/art-gen/generate.mjs:8`) |
| `tools/art-gen/build-prompts.mjs` | `tools/art-gen/build-prompts.mjs:1` | Rebuilds `prompts.json` from `checklist.csv` and `expansion.mjs`; `--check` mode (`tools/art-gen/build-prompts.mjs:4`) |
| Viewer | `apps/viewer/index.html:10` → `apps/viewer/src/main.tsx:9` | Vite dev server port 5173 (`apps/viewer/vite.config.ts:17`); scripts `dev`, `build`, `preview`, `test` in `apps/viewer/package.json` |
| Docker image | `Dockerfile:15`, `Dockerfile:24` | Builds `tektomancer-cli` and `tektomancer-server` (`Dockerfile:21`), non-root user, optional AI library stacked under `/opt/tektomancer/library/ai` via `--build-context artlib=` (`Dockerfile:11`); entrypoint `tektomancer-entrypoint` (`Dockerfile:43`) runs `tektomancer-server --world ${TEKTOMANCER_WORLD:-/worlds/world} --host 0.0.0.0 --port 8787` (`tools/docker-entrypoint.sh:22`); `HEALTHCHECK` runs `tektomancer-server --probe` (`Dockerfile:41`) |
| Release workflow | `.github/workflows/release.yml:5`, triggered by `v*` tags (`.github/workflows/release.yml:9`) | Jobs `verify` (`.github/workflows/release.yml:24`), `binaries` (`.github/workflows/release.yml:59`), `image` (`.github/workflows/release.yml:95`), `release` (`.github/workflows/release.yml:173`); helper scripts `tools/release.sh`, `tools/package-release.sh`, `tools/smoke-binaries.sh`, `tools/docker-smoke.sh` |
| Pages workflow | `.github/workflows/pages.yml:1`, triggered by pushes to `main` touching `site/**` or the workflow file, and by `workflow_dispatch` (`.github/workflows/pages.yml:3-6`) | Job `deploy` uploads `site/` as the GitHub Pages artifact and deploys it (`.github/workflows/pages.yml:17-30`); builds nothing |
| `tools/release-gates.sh` | `tools/release-gates.sh:1` | Builds once and runs every wall-clock release gate (`GATE <name> <measured_ms> <budget_ms>` lines), writes a Markdown receipt (`tools/release-gates.sh:7`, `tools/release-gates.sh:20`, `tools/release-gates.sh:81`) |
| `contract-kit/check.mjs` | `contract-kit/check.mjs:1` | Replays every manifest case against a running tektomancer-server and compares status, content type, listed headers and body (`contract-kit/check.mjs:1`) |
| `tools/art-gen/safety.mjs` | `tools/art-gen/safety.mjs:1` | Spend and image caps and POST reconciliation used by `generate.mjs` (`tools/art-gen/safety.mjs:1`) |

The public library entry points of `tektomancer` (generation, `World::load` `crates/tektomancer/src/world.rs:33`, exports) are the in-process API every Rust consumer above uses.

## Communication

### HTTP (tektomancer-server)

Transport is axum 0.8 over hyper HTTP/1 only (`crates/tektomancer-server/Cargo.toml:32`, `crates/tektomancer-server/Cargo.toml:44`). No websocket, SSE, message queue or event bus exists. Every route is registered in `router` (`crates/tektomancer-server/src/routes.rs:26`) under the `/v1` prefix (`crates/tektomancer-server/src/routes.rs:77`); `/v1/tactical` is a nested router (`crates/tektomancer-server/src/tactical/routes.rs:33`). Unmatched paths go to `not_found` (`crates/tektomancer-server/src/routes.rs:229`, `crates/tektomancer-server/src/routes.rs:229`). CORS admits only `localhost`, `127.0.0.1` and `[::1]` origins, methods GET/HEAD/POST/DELETE/OPTIONS, and exposes `ETag`, `X-Tektomancer-Cache`, `Location` and the sheet-mapping header (`crates/tektomancer-server/src/routes.rs:108`). World work runs on Tokio's blocking pool through `blocking` (`crates/tektomancer-server/src/routes.rs:140`). Connection limits and header read timeout are applied in `serve` (`crates/tektomancer-server/src/serve.rs:41`).

Payload field tables live in `09-interfaces.md`; each row cites its section there.

| Method | Path | Handler | Payload (request → response) |
|---|---|---|---|
| GET | `/v1/health` | `crates/tektomancer-server/src/routes.rs:233` | none → `Health`; `09-interfaces.md § GET /v1/health` |
| GET | `/v1/world` | `crates/tektomancer-server/src/routes.rs:242` | none → `WorldInfo` (carries `versions`, `crates/tektomancer-server/src/versions.rs:1`); `09-interfaces.md § GET /v1/world` |
| GET | `/v1/cell/{gx}/{gy}` | `crates/tektomancer-server/src/routes.rs:250` | path `gx`,`gy: u32` → `CellSample`; `09-interfaces.md § GET /v1/cell/{gx}/{gy}` |
| GET | `/v1/area/{ax}/{ay}/cells` | `crates/tektomancer-server/src/routes.rs:263` | path + `format` query → JSON `AreaCells` or `ARDACOLS` binary; `09-interfaces.md § GET /v1/area/{ax}/{ay}/cells` |
| GET | `/v1/area/{ax}/{ay}/rivers` | `crates/tektomancer-server/src/routes.rs:311` | path → `AreaRivers`; `09-interfaces.md § GET /v1/area/{ax}/{ay}/rivers` |
| GET | `/v1/area/{ax}/{ay}/lakes` | `crates/tektomancer-server/src/routes.rs:326` | path → `AreaLakes`; `09-interfaces.md § GET /v1/area/{ax}/{ay}/lakes` |
| GET | `/v1/point` | `crates/tektomancer-server/src/routes.rs:341` | query `x_m`,`y_m: f64` → `PointSample`; `09-interfaces.md § GET /v1/point` |
| GET | `/v1/overview.png` | `crates/tektomancer-server/src/overview/routes.rs:41` | query (incl. `overlay=society|none`, `crates/tektomancer-server/src/overview/routes.rs:58`) → PNG; `09-interfaces.md § GET /v1/overview.png` |
| GET | `/v1/tiles/overview/{z}/{x}/{y}` | `crates/tektomancer-server/src/overview/routes.rs:69` | path (`{y}` carries the image extension) + query (`overlay`, `labels`, `crates/tektomancer-server/src/overview/routes.rs:58`, `crates/tektomancer-server/src/routes.rs:187`) → PNG/WebP tile; `09-interfaces.md § GET /v1/tiles/overview/{z}/{x}/{y}.webp`, `§ GET /v1/tiles/overview/{z}/{x}/{y}.png` |
| GET | `/v1/tiles/relief/{z}/{x}/{y}` | `crates/tektomancer-server/src/overview/routes.rs:107` | path + `labels` query → WebP tile; `09-interfaces.md § GET /v1/tiles/relief/{z}/{x}/{y}.webp` |
| POST | `/v1/npc/population` | `crates/tektomancer-server/src/npc.rs:228` | JSON `PopulationRequest` (body limit `npc::MAX_BODY_BYTES`, `crates/tektomancer-server/src/routes.rs:47`) → population JSON; `09-interfaces.md § POST /v1/npc/population` |
| POST | `/v1/npc/generate` | `crates/tektomancer-server/src/npc.rs:257` | JSON body (limit `npc::MAX_GENERATE_BODY_BYTES`, `crates/tektomancer-server/src/npc.rs:35`, `crates/tektomancer-server/src/routes.rs:51`) → one generated NPC; `09-interfaces.md § POST /v1/npc/generate` |
| GET | `/v1/npc/occupations` | `crates/tektomancer-server/src/npc.rs:274` | none → every job and office key of `POST /v1/npc/generate` from the bundled tables; `09-interfaces.md § GET /v1/npc/occupations` |
| GET | `/v1/npc/demo` | `crates/tektomancer-server/src/npc.rs:240` | none → demo population; `09-interfaces.md § GET /v1/npc/demo` |
| GET | `/v1/npc/demo/{npc_id}` | `crates/tektomancer-server/src/npc.rs:248` | path → one NPC; `09-interfaces.md § GET /v1/npc/demo/{npc_id}` |
| GET | `/v1/npc/{npc_id}` | `crates/tektomancer-server/src/npcs/mod.rs:207` | path → stored NPC; `09-interfaces.md § GET /v1/npc/{npc_id}` |
| GET | `/v1/npcs` | `crates/tektomancer-server/src/npcs/mod.rs:116` | query → `NpcPage`; `09-interfaces.md § GET /v1/npcs` |
| GET | `/v1/buildings/{building}/residents` | `crates/tektomancer-server/src/npcs/mod.rs:144` | path → NPC list; `09-interfaces.md § GET /v1/buildings/{building}/residents` |
| GET | `/v1/buildings/{building}/workers` | `crates/tektomancer-server/src/npcs/mod.rs:153` | path → NPC list; `09-interfaces.md § GET /v1/buildings/{building}/workers` |
| GET | `/v1/settlements` | `crates/tektomancer-server/src/npcs/mod.rs:116` | query → settlement list; `09-interfaces.md § GET /v1/settlements` |
| GET | `/v1/settlements/{id}` | `crates/tektomancer-server/src/realms.rs:100` | path → settlement; `09-interfaces.md § GET /v1/settlements/{id}` |
| GET | `/v1/settlements/{id}/plan` | `crates/tektomancer-server/src/people.rs:91` | path → town plan; `09-interfaces.md § GET /v1/settlements/{id}/plan` |
| GET | `/v1/settlements/{id}/npcs` | `crates/tektomancer-server/src/people.rs:107` | path → NPC list; `09-interfaces.md § GET /v1/settlements/{id}/npcs` |
| GET | `/v1/gazetteer` | `crates/tektomancer-server/src/gazetteer.rs:52` | query `kind`, `bbox`, `min_rank` → named natural features and settlements as map labels (404 without `society/gazetteer.json`); `09-interfaces.md § GET /v1/gazetteer` |
| GET | `/v1/realms` | `crates/tektomancer-server/src/realms.rs:74` | none → realm list; `09-interfaces.md § GET /v1/realms` |
| GET | `/v1/realms/{id}` | `crates/tektomancer-server/src/realms.rs:100` | path → realm detail; `09-interfaces.md § GET /v1/realms/{id}` |
| GET | `/v1/schema` | `crates/tektomancer-server/src/schema/routes.rs:34` | none → schema index; `09-interfaces.md § GET /v1/schema` |
| GET | `/v1/schema/{name}` | `crates/tektomancer-server/src/schema/routes.rs:42` | path → JSON Schema; `09-interfaces.md § GET /v1/schema/{Name}.json` |
| GET | `/v1/tactical/layouts` | `crates/tektomancer-server/src/tactical/routes.rs:212` | none → `TacticalLayouts`; `09-interfaces.md § GET /v1/tactical/layouts` |
| GET | `/v1/tactical/layout/{file}` | `crates/tektomancer-server/src/tactical/routes.rs:219` | path (`name` or `name.png`) → layout JSON or PNG; `09-interfaces.md § GET /v1/tactical/layout/{name}`, `§ GET /v1/tactical/layout/{name}.png` |
| GET | `/v1/tactical/layout/{name}/tiles/{z}/{x}/{y}` | `crates/tektomancer-server/src/tactical/routes.rs:251` | path → WebP tile; `09-interfaces.md § GET /v1/tactical/layout/{name}/tiles/{z}/{x}/{y}.webp` |
| POST | `/v1/tactical/render` | `crates/tektomancer-server/src/tactical/routes.rs:308` | `TacticalLayout` JSON body (limit `max_body_bytes`, `crates/tektomancer-server/src/tactical/routes.rs:40`) → PNG; `09-interfaces.md § POST /v1/tactical/render` |
| GET | `/v1/tactical/cell/{gx}/{gy}` | `crates/tektomancer-server/src/tactical/world_routes.rs:141` | path (`gy` or `gy.png`) + query → `TacticalBlockDto` JSON or PNG; `09-interfaces.md § GET /v1/tactical/cell/{gx}/{gy}`, `§ GET /v1/tactical/cell/{gx}/{gy}.png` |
| GET | `/v1/tactical/cell/{gx}/{gy}/scene` | `crates/tektomancer-server/src/tactical/scene.rs:170` | path + query → `TacticalScene`; `09-interfaces.md § GET /v1/tactical/cell/{gx}/{gy}/scene` |
| GET | `/v1/tactical/cell/{gx}/{gy}/tiles/{z}/{x}/{y}` | `crates/tektomancer-server/src/tactical/world_routes.rs:170` | path + query → WebP tile; `09-interfaces.md § GET /v1/tactical/cell/{gx}/{gy}/tiles/{z}/{x}/{y}.webp` |
| GET | `/v1/tactical/window` | `crates/tektomancer-server/src/tactical/world_routes.rs:266` | query → window JSON; `09-interfaces.md § GET /v1/tactical/window` |
| GET | `/v1/tactical/window.png` | `crates/tektomancer-server/src/tactical/world_routes.rs:288` | query → PNG; `09-interfaces.md § GET /v1/tactical/window.png` |
| GET | `/v1/tactical/window/tiles/{z}/{x}/{y}` | `crates/tektomancer-server/src/tactical/world_routes.rs:276` | path + query → WebP tile; `09-interfaces.md § GET /v1/tactical/window/tiles/{z}/{x}/{y}.webp` |
| GET | `/v1/tactical/library` | `crates/tektomancer-server/src/tactical/world_routes.rs:297` | none → `TacticalLibraryDto`; `09-interfaces.md § GET /v1/tactical/library` |
| GET | `/v1/tactical/library/asset/{id}.png` | `crates/tektomancer-server/src/tactical/library_asset.rs` | none → PNG of any library asset; `09-interfaces.md § GET /v1/tactical/library/asset/{id}.png` |
| POST | `/v1/tactical/prefetch` | `crates/tektomancer-server/src/tactical/routes.rs:68` | JSON `PrefetchRequest` → 202 `PrefetchAccepted`; `09-interfaces.md § POST /v1/tactical/prefetch` |
| POST | `/v1/tactical/bake` | `crates/tektomancer-server/src/tactical/bake_routes.rs:45` | JSON `BakeRequest` (body limit `max_body_bytes`, `crates/tektomancer-server/src/tactical/bake_routes.rs:39`) → `202 BakeAccepted` (`200` once finished); `09-interfaces.md § POST /v1/tactical/bake` |
| GET | `/v1/tactical/bake/{id}` | `crates/tektomancer-server/src/tactical/bake_routes.rs:79` | path → `BakeStatus`; `09-interfaces.md § GET /v1/tactical/bake/{id}` |
| DELETE | `/v1/tactical/bake/{id}` | `crates/tektomancer-server/src/tactical/bake_routes.rs:91` | path → `204`, frees the tile set; `09-interfaces.md § POST /v1/tactical/bake` |
| GET | `/v1/tactical/bake/{id}/tiles/{z}/{x}/{y}` | `crates/tektomancer-server/src/tactical/bake_routes.rs:99` | path → WebP tile (strong `ETag`, `Cache-Control: no-store`); `09-interfaces.md § GET /v1/tactical/bake/{id}/tiles/{z}/{x}/{y}.webp` |
| GET | `/v1/tactical/dungeon` | `crates/tektomancer-server/src/tactical/dungeon.rs:112` | query → dungeon layout JSON; `09-interfaces.md § GET /v1/tactical/dungeon` |
| GET | `/v1/tactical/dungeon.png` | `crates/tektomancer-server/src/tactical/dungeon.rs:150` | query → PNG; `09-interfaces.md § GET /v1/tactical/dungeon.png` |
| GET | `/v1/tactical/dungeon/scene` | `crates/tektomancer-server/src/tactical/dungeon.rs:129` | query → scene JSON; `09-interfaces.md § GET /v1/tactical/dungeon/scene` |
| GET | `/v1/sites` | `crates/tektomancer-server/src/sites/routes.rs:52` | optional `bbox`, `kind` → `SiteList`; `09-interfaces.md § GET /v1/sites` |
| GET | `/v1/sites/{id}` | `crates/tektomancer-server/src/sites/routes.rs:99` | none → `Site`; `09-interfaces.md § GET /v1/sites/{id}` |
| GET | `/v1/sites/{id}/levels/{n}` and `{n}.png` | `crates/tektomancer-server/src/sites/routes.rs:126` | none → `SiteLevel`; `ppsq`, `grid` → PNG; `09-interfaces.md § GET /v1/sites/{id}/levels/{n}`, `§ GET /v1/sites/{id}/levels/{n}.png` |
| GET | `/v1/sites/{id}/levels/{n}/scene` | `crates/tektomancer-server/src/sites/routes.rs:215` | none → scene JSON; `09-interfaces.md § GET /v1/sites/{id}/levels/{n}/scene` |

Wire types are exported as TypeScript by ts-rs into `bindings/ts/tektomancer/` (`09-interfaces.md § bindings/ts/tektomancer`); `cargo test -p tektomancer-server bindings` fails when they are stale (`crates/tektomancer-server/src/bindings.rs:1`). The schema freeze guard compares each JSON Schema with a committed baseline and lists breaking changes (`crates/tektomancer-server/src/schema/tests.rs`); version families are in `crates/tektomancer-server/src/versions.rs:1`.

### HTTP clients

| Client → server | Send site | Calls | Payload |
|---|---|---|---|
| Viewer → tektomancer-server | `TektomancerClient` `apps/viewer/src/api/client.ts:171`; JSON reads via `contractJson` `apps/viewer/src/api/client.ts:241` | health, world, cell, point, area cells (JSON and `?format=bin`), rivers, lakes, overview/relief tile templates, tactical layouts/layout/tiles/library/cell/scene/render/prefetch (`apps/viewer/src/api/client.ts:246`–`apps/viewer/src/api/client.ts:389`) | Same types as the server rows above, imported from `@tektomancer` (`apps/viewer/src/api/client.ts:20`); binary area layout parsed by `parseAreaColumnsBin` (`apps/viewer/src/api/areaBin.ts:27`). The viewer calls none of the NPC, settlement, schema, window or dungeon routes |
| art-gen → Slopify (external, `SLOPIFY_URL`, default `http://127.0.0.1:6969`) | `client` `tools/art-gen/slopify.mjs:26`, `fetch` at `tools/art-gen/slopify.mjs:31` | `/api/health`, `/api/channels`, `/api/prompts`, `/api/providers`, `/api/staging/images`, `/api/projects`, `/api/projects/batch`, `/api/projects/{id}`, `/api/projects/{id}/cancel` (`tools/art-gen/generate.mjs:64`–`tools/art-gen/submit.mjs:204`) | Batch body built by `batchBody` (`tools/art-gen/batches.mjs:50`), single-project body by `projectBody` (`tools/art-gen/batches.mjs:99`); GETs retry with delays `[2,5,10,20,30,60]` s, writes do not (`tools/art-gen/slopify.mjs:24`) |

### In-process and file handoffs

Everything else is synchronous in-process calls plus files.

| Send site → receive site | Request | Return |
|---|---|---|
| `run_generate` `crates/tektomancer-cli/src/generate.rs:45` → `tektomancer::generate` `crates/tektomancer/src/lib.rs:45` → `tektomancer_gen::generate_world` | `seed: u64`, `GenerateConfig`, `out: &Path` | `Manifest` or `GenError`; world directory on disk |
| `run_generate` `crates/tektomancer-cli/src/generate.rs:45` → `tektomancer::generate_from_fine_recipe` `crates/tektomancer/src/lib.rs:87` → `tektomancer_gen::orchestrator::generate_world_with_fine_recipe` | `seed`, `GenerateConfig`, `out`, `FineDeliveryLimits`, `recipe_version: u16` (4–9) | `Manifest` or `GenError::Validation` for an unsupported recipe (`crates/tektomancer/src/lib.rs:95`) |
| `tektomancer_settle::generate` `crates/tektomancer-settle/src/lib.rs:208` → `tektomancer::World::load`, `pipeline::run` | `world_dir: &Path`, `budget: u64` | `(Society, PathBuf)`; writes `settlements.json`, `roads.json`, `realms.json`, `names.json`, `gazetteer.json`, `landuse.bin`, `realms.bin`, `roads.bin`, `stats.json` under `<world>/society/` (`crates/tektomancer-settle/src/lib.rs:101`–`crates/tektomancer-settle/src/lib.rs:162`) |
| `tektomancer_people::build` `crates/tektomancer-people/src/build.rs:45` → `compute` `crates/tektomancer-people/src/build.rs:60` → `tektomancer_society::simulate_society` `crates/tektomancer-people/src/build.rs:80` → `tektomancer_npc::Generator::with_notables` `crates/tektomancer-people/src/build.rs:101` | `world_dir`; reads `<world>/society/` files written by tektomancer-settle | `BuildReport`; writes `society.json` and `notables.json` (`crates/tektomancer-people/src/build.rs:48`) |
| `Pipeline::window` `crates/tektomancer-blocks/src/pipeline.rs:176` → `tektomancer_refine::refine` `crates/tektomancer-refine/src/block.rs:348` (per cell, cached, `crates/tektomancer-blocks/src/pipeline.rs:138`) | `(gsx0, gsy0, w, h)` window in squares, `&Library`, optional `&dyn Overlays` | `Composed { layout: TacticalLayout, rules: RulesSidecar, meta: MapMeta, owners }` (`crates/tektomancer-blocks/src/pipeline.rs:28`) or `BlocksError` |
| `tektomancer-blocks` society overlays → `tektomancer_ways::apply_ways` `crates/tektomancer-blocks/src/society/layers.rs:173`, `tektomancer_fields::generate` `crates/tektomancer-blocks/src/society/layers.rs:411`, `tektomancer_town::block::generate` `crates/tektomancer-blocks/src/society/town.rs:164` | layout window, world roads/rivers/land use and town plans from `tektomancer_people::World` | Overlay squares composed by `compose_all` (`crates/tektomancer-blocks/src/overlays/compose.rs:307`) |
| Bake handler `crates/tektomancer-server/src/tactical/bake_routes.rs:45` → `Baker::submit` `crates/tektomancer-server/src/tactical/bake.rs:177` → worker `work` `crates/tektomancer-server/src/tactical/bake.rs:319` | `BakeRequest` (client-edited cell layout) on a bounded queue of `QUEUE_JOBS` (`crates/tektomancer-server/src/tactical/bake.rs:37`); the cell is spliced into its apron block by `crates/tektomancer-server/src/tactical/splice.rs` | Content-addressed job id in `202 BakeAccepted`; finished tile sets wait in the byte-budgeted `bake_store` until `DELETE` or eviction (`crates/tektomancer-server/src/tactical/bake.rs:1`) |
| Overview export with society → `tektomancer_midzoom::export::export_overview` `crates/tektomancer-midzoom/src/export.rs:68` | world, quality, `(MapStyle, look)`, `SocietyMode` | PNG path; overviews take `tektomancer_settle::render::band::SocietyBandOverlay`, which paints land tone, roads and tier symbols into the streamed bands through `tektomancer_render::BandOverlay` (`crates/tektomancer-midzoom/src/export.rs:79`, `crates/tektomancer-settle/src/render/band.rs:293`, `crates/tektomancer-render/src/overlay.rs:18`); areas take the relief tiles' worked land (`crates/tektomancer-midzoom/src/export.rs:103`) |
| Server relief tiles → `tektomancer_midzoom::render_tile` `crates/tektomancer-server/src/relief.rs:144` | `ReliefWorld`, `Pyramid`, `z, x, y` | RGBA tile, encoded by the server |
| Prefetch handler `crates/tektomancer-server/src/tactical/routes.rs:80` → `Prefetcher::submit` `crates/tektomancer-server/src/tactical/prefetch.rs:158` → worker `work` `crates/tektomancer-server/src/tactical/prefetch.rs:250` | internal `Job { req: BlockRequest, ppsq: u32, image: bool, world: (i64, i64) }` on a mutex+condvar `VecDeque` (`crates/tektomancer-server/src/tactical/prefetch.rs:111`, `crates/tektomancer-server/src/tactical/prefetch.rs:110`); `BlockRequest { gsx0, gsy0: i64, w, h: u32, demo_at: Option<[i64; 2]> }` (`crates/tektomancer-server/src/tactical/block.rs:74`) | No return to the client beyond 202; workers fill the same caches requests read (`crates/tektomancer-server/src/tactical/prefetch.rs:18`) |
| `generate.mjs` → `tektomancer tactical import` | files on disk: downloaded raw images plus `import.toml` (`tools/art-gen/manifest.mjs:82`, `tools/art-gen/submit.mjs:49`) | `tektomancer_art_import::import` reads `raw_dir` and writes a library plus `report.md` (`crates/tektomancer-cli/src/tactical_import.rs:51`, `crates/tektomancer-cli/src/tactical_import.rs:74`) |

## Composition

No DI container exists in any crate; wiring is plain values, `Arc`s and trait objects built in `main` or `open` functions.

- `tektomancer` CLI: `main` parses clap once and matches `Command` to private handlers (`crates/tektomancer-cli/src/main.rs:414`); handlers call library functions directly (`crates/tektomancer-cli/src/society.rs:29`, `crates/tektomancer-cli/src/tactical.rs:94`, `crates/tektomancer-cli/src/dungeon.rs:88`).
- tektomancer-server: `main` builds `ServerConfig` from flags (`crates/tektomancer-server/src/main.rs:81`), then `AppState::open` (`crates/tektomancer-server/src/state.rs:150`) wires, in order: admission (`config.admit`), optional sheet mapping, `WorldQuery::open`, `Tactical::open` with the library stack, `tektomancer_people::shared::SharedSource::open`, an optional `tektomancer_people::World` when `society/settlements.json` exists (with `warm_towns`), `tektomancer_blocks::society::SocietyOverlays`, a `tektomancer_midzoom::Landscape`, the `RefineBlocks` block source installed via `set_block_source` (`crates/tektomancer-server/src/tactical/mod.rs:272`), `Overview`, `Relief` (gazetteer labels enabled on both when `society/gazetteer.json` loaded, `crates/tektomancer-server/src/state.rs:78`), the `area_builds` semaphore, the `Prefetcher` and the `Baker` (`crates/tektomancer-server/src/state.rs:38`–`crates/tektomancer-server/src/state.rs:91`). `router(Arc<AppState>)` attaches the state (`crates/tektomancer-server/src/routes.rs:26`). `BlockSource` is the replaceable seam for tactical blocks (`crates/tektomancer-server/src/tactical/block.rs:166`, `crates/tektomancer-server/src/state.rs:198`). Between opening `people` and the overlays it places the world's dungeon and cave sites (`sites::Sites::place`, `crates/tektomancer-server/src/state.rs:160`; logic/18 §site-place) and wraps the society overlays in `tektomancer_blocks::sites::SiteOverlays` with the sites' entrances (`crates/tektomancer-server/src/state.rs:140`); the listener binds only after `open` returns.
- `RefineBlocks::new` composes a `tektomancer_blocks::Pipeline` over a `SharedSource` with the overlays `state.rs` hands it: the society's and the sites' entrances (`crates/tektomancer-server/src/tactical/refine_blocks.rs:73`).
- tektomancer-midzoom binary: `World::load` → `ReliefWorld::new` → optional `Landscape::open` → `render_window` (`crates/tektomancer-midzoom/src/bin/tektomancer-midzoom.rs:43`, `crates/tektomancer-midzoom/src/bin/tektomancer-midzoom.rs:50`, `crates/tektomancer-midzoom/src/bin/tektomancer-midzoom.rs:53`, `crates/tektomancer-midzoom/src/bin/tektomancer-midzoom.rs:74`).
- tektomancer-settle: `generate` loads the world, stitches a grid (`load::load_grid`), runs `pipeline::run`, then writes all files only after every encoding succeeds (`crates/tektomancer-settle/src/lib.rs:209`–`crates/tektomancer-settle/src/lib.rs:217`, `crates/tektomancer-settle/src/lib.rs:180`). `pipeline::run` sequences tags, suitability, placement, seats, cultures, land use, cost surface, roads, crossings, realms and naming (`crates/tektomancer-settle/src/pipeline.rs:56`).
- tektomancer-people: `plan_all` plans settlements on scoped threads in chunks, preserving settlement order (`crates/tektomancer-people/src/build.rs:132`); society simulation and NPC generation follow sequentially (`crates/tektomancer-people/src/build.rs:80`).
- tektomancer-blocks: `Pipeline::refine_all` refines missing cells on scoped threads, then `assemble` joins blocks and overlays are composed (`crates/tektomancer-blocks/src/pipeline.rs:154`, `crates/tektomancer-blocks/src/pipeline.rs:238`).
- Viewer: `createRoot(...).render(<App/>)` (`apps/viewer/src/main.tsx:9`); `App` holds one `TektomancerClient` memoised on the API base (`apps/viewer/src/App.tsx:26`).

## Frontend

`apps/viewer` is a developer viewer for the tektomancer-server v1 API (`apps/viewer/package.json:5`), not a player-facing product.

| Aspect | Fact |
|---|---|
| Rendering model | Client-only SPA: one `index.html` with `#root` and a module script (`apps/viewer/index.html:9`, `apps/viewer/index.html:10`); React 19 `createRoot` under `StrictMode` (`apps/viewer/src/main.tsx:9`). No SSR/SSG |
| Build | Vite with `@vitejs/plugin-react`; `build` = `tsc -b && vite build`; Vitest in node environment for `src/**/*.test.ts` (`apps/viewer/package.json:10`, `apps/viewer/vite.config.ts:12`, `apps/viewer/vite.config.ts:20`); `npm run licences` checks the npm runtime licence policy and `licenceNotices()` writes bundle notices (`apps/viewer/package.json:15`, `apps/viewer/vite.config.ts:12`, `apps/viewer/licence-policy.json:1`) |
| Routing | Hash routing without a router library: `VIEWS = world, area, tactical, cell, editor` read from `location.hash` and a `hashchange` listener (`apps/viewer/src/App.tsx:12`, `apps/viewer/src/App.tsx:17`, `apps/viewer/src/App.tsx:33`). `tactical`, `cell`, `editor` render without `/v1/world` (`apps/viewer/src/App.tsx:15`) |
| Views | `WorldView` (Leaflet overview/relief pyramid, `apps/viewer/src/views/WorldView.tsx:17`), `AreaView` (canvas heatmap, `apps/viewer/src/views/AreaView.tsx:32`), `TacticalView` (layout pyramid, `apps/viewer/src/views/TacticalView.tsx:32`), `TacticalCellView` (world tactical cells with prefetch, `apps/viewer/src/views/TacticalCellView.tsx:15`), `LayoutEditor` (edits ground and POSTs to `/v1/tactical/render`, `apps/viewer/src/views/LayoutEditor.tsx:31`), `CellInspector` (`apps/viewer/src/views/CellInspector.tsx:6`) |
| Map library | Leaflet 1.9 with a flat CRS aligned to the server pyramid (`apps/viewer/package.json:18`, `apps/viewer/src/geo/leafletCrs.ts:3`); `TacticalMap` loads tiles with `fetch` to read `ETag` and `X-Tektomancer-Cache` (`apps/viewer/src/components/FetchTileLayer.ts:7`) |
| Design system | None: one hand-written `src/styles.css` plus Leaflet's CSS (`apps/viewer/src/main.tsx:3`, `apps/viewer/src/main.tsx:4`); no component library dependency (`apps/viewer/package.json:17`) |
| API-client seam | `TektomancerClient` (`apps/viewer/src/api/client.ts:171`) with base resolved from `?api=`, then `localStorage` key `tektomancer-viewer.apiBase`, then `VITE_TEKTOMANCER_API`, then `http://localhost:8787` (`apps/viewer/src/config.ts:9`, `apps/viewer/src/api/client.ts:57`); response types come from ts-rs bindings via the `@tektomancer` alias (`apps/viewer/vite.config.ts:14`), with runtime shape checks in `apps/viewer/src/api/tactical.ts` and `apps/viewer/src/api/scene.ts` |

No other human-facing UI exists: the Rust binaries are CLIs and tektomancer-server serves JSON and images only.
