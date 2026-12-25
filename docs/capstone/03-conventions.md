---
generated_at_commit: b6cae7350f6b
generated_date: 2026-10-13
capstone_version: 7.0.1
content_hash: 8567dd9aac32
paths_covered:
  - ":(top)Cargo.toml"
  - ":(top)deny.toml"
  - ":(top)rust-toolchain.toml"
  - ":(top)CHANGELOG.md"
  - ":(top).github/workflows/**"
  - ":(top)crates/*/Cargo.toml"
  - ":(top)crates/*/src/**"
  - ":(top)crates/*/tests/**"
  - ":(top)crates/*/data/**"
  - ":(top)crates/tektomancer-server/mappings/**"
  - ":(top)tests/**"
  - ":(top)apps/viewer/tsconfig.app.json"
  - ":(top)apps/viewer/licence-policy.json"
  - ":(top)apps/viewer/package.json"
  - ":(top)crates/*/examples/**"
---

# Conventions

Scope: the 23 Rust crates under `crates/`, the root workspace package, CI and the design-ledger fragments. The TS viewer (`apps/viewer/`) and the Node art tooling (`tools/art-gen/`) are covered only where named (shallow).

## Paradigm

Every crate is a library of plain functions over owned or borrowed data; a stage takes its inputs as arguments and returns a value. Entry points follow a `generate`/`refine`/`build_*` naming pattern:

| Crate | Entry point | Site |
|---|---|---|
| `tektomancer` | `generate` (world) | `crates/tektomancer/src/lib.rs:45` |
| `tektomancer-settle` | `generate(world_dir, budget)` | `crates/tektomancer-settle/src/lib.rs:171` |
| `tektomancer-society` | `simulate_society` | `crates/tektomancer-society/src/lib.rs:135` |
| `tektomancer-town` | `plan::generate`, `block::generate` | `crates/tektomancer-town/src/plan/mod.rs:60`, `crates/tektomancer-town/src/block/mod.rs:135` |
| `tektomancer-refine` | `refine_block`, `refine` | `crates/tektomancer-refine/src/lib.rs:68`, `crates/tektomancer-refine/src/block.rs:200` |
| `tektomancer-fields` | `fields_window`, `generate` | `crates/tektomancer-fields/src/window.rs:59`, `crates/tektomancer-fields/src/window.rs:100` |
| `tektomancer-ways` | `apply_ways` (mutates a passed layout) | `crates/tektomancer-ways/src/lib.rs:103` |
| `tektomancer-dungeon` | `generate(&Params)` | `crates/tektomancer-dungeon/src/lib.rs:227` |
| `tektomancer-scene` | `build_scene` | `crates/tektomancer-scene/src/lib.rs:47` |
| `tektomancer-midzoom` | `refine_tile` | `crates/tektomancer-midzoom/src/lib.rs:61` |
| `tektomancer-tactical` | `placeholders::generate`, `compose::render*` | `crates/tektomancer-tactical/src/placeholders/mod.rs:217`, `crates/tektomancer-tactical/src/lib.rs:24` |

Product crates exchange data through JSON files and serde types, not through each other's Rust types. A consumer crate declares its own mirror of the producer's records in `src/input.rs` (or `src/site.rs`), field for field, and ignores fields it does not use: `crates/tektomancer-ways/src/input.rs:4`, `crates/tektomancer-fields/src/input.rs:1`, `crates/tektomancer-society/src/lib.rs:8`, `crates/tektomancer-npc/src/input.rs:49`. What several crates must agree on is not mirrored: the enums `Tier`, `SettlementFunction`, `RoadClass`, `CrossingKind`, `BuildingFunction`, `Craft`, `Biome`, `Cover` and `LandUse`, the ids and their serde adapter come from `tektomancer-ids`. Where a published schema fixes its own variant list the crate keeps its enum and converts (`tektomancer-town` `BuildingFunction`, the server's `npc_dto` inputs). `tektomancer-ids` holds the canonical enums and ids that must agree byte for byte (`crates/tektomancer-ids/src/lib.rs:3`).

The server is the one async component: axum handlers on tokio, with blocking world work moved to `spawn_blocking` (`crates/tektomancer-server/src/routes.rs:148`, `crates/tektomancer-server/src/main.rs:86`) and data-parallel work on rayon (`crates/tektomancer-server/src/query.rs:13`).

Lazy shared state uses `OnceLock`: the facade's per-area caches (`crates/tektomancer/src/world.rs:23`), embedded data tables parsed on first use (`crates/tektomancer-npc/src/data/mod.rs:25`, `crates/tektomancer-names/src/filter.rs:39`), and per-plan derived values (`crates/tektomancer-town/src/plan/types.rs:356`, `crates/tektomancer-town/src/plan/types.rs:365`). No `lazy_static`, `LazyLock` or `thread_local` in `crates/`.

Arithmetic: world generation, export and the core codec are integer/fixed-point (no `f32`/`f64` tokens in `tektomancer-core`, `tektomancer`, `tektomancer-ids`, `tektomancer-names`, `tektomancer-npc`, `tektomancer-society`; three in `tektomancer-gen`). The tactical and settlement crates compute in floating point: token counts of `f64|f32` in `src/` are `tektomancer-tactical` 716, `tektomancer-refine` 359, `tektomancer-fields` 328, `tektomancer-settle` 270, `tektomancer-town` 269, `tektomancer-ways` 179, `tektomancer-art-import` 141, `tektomancer-server` 132, `tektomancer-midzoom` 90. `tektomancer-midzoom` documents its tile values as integer (`crates/tektomancer-midzoom/src/lib.rs:20`).

## Naming

| Convention | Observed form | Example |
|---|---|---|
| Crate and program names | crates `tektomancer-<domain>`, with the facade `tektomancer`; programs `tekto` (the CLI) and `tekto-<domain>`, so that what people type stays short | `crates/tektomancer-cli/Cargo.toml:11` |
| Crate error type | `<Domain>Error` in `src/error.rs` (or `lib.rs`), one per crate | `crates/tektomancer-town/src/error.rs:8`, `crates/tektomancer-wfc/src/lib.rs:28` |
| Result alias | `<Domain>Result<T>` where present (2 crates) | `crates/tektomancer-server/src/error.rs:247`, `crates/tektomancer-art-import/src/error.rs:46` |
| Per-crate RNG module | `src/rng.rs` (`tektomancer-core`, `tektomancer-names`, `tektomancer-npc`, `tektomancer-settle`, `tektomancer-society`, `tektomancer-town`, `tektomancer-dungeon`), `src/hash.rs` in `tektomancer-wfc`: the crate's keying and its draws, over the generator and hashes of `tektomancer-ids` (`src/hash.rs`); `tektomancer-core` (ChaCha8) and `tektomancer-npc` (xoshiro256\*\*) keep their own generators | `crates/tektomancer-town/src/rng.rs:1` |
| Units in names | Suffixes `_mm`, `_m`, `_dm`, `_um`, `_km`, `_deg`, `_milli_deg`; newtypes `HeightMm`, `DischargeMilli` | `crates/tektomancer-core/src/cell.rs:66`, `crates/tektomancer-core/src/fixed.rs:26` |
| Grid-distinct coordinates | Separate newtypes per grid (`AreaCoord`, `CellCoord`, `CellKey`) | `crates/tektomancer-core/src/coords.rs:3`, `crates/tektomancer-refine/src/source.rs:16` |
| Serialized enums | `#[serde(rename_all = "snake_case")]` (125 uses, 62 files); no other `rename_all` style | `crates/tektomancer-ids/src/road.rs:12` |
| Strict wire types | `#[serde(deny_unknown_fields)]` (98 uses, 21 files), on tactical, scene and server DTOs | `crates/tektomancer-tactical/src/layout.rs:14` |
| Ids on the wire | u64 newtypes serialized as decimal JSON strings, integers accepted on input | `crates/tektomancer-ids/src/ids.rs:3` |
| Format versions | Every persisted or served document has a `*_VERSION`/`*_FORMAT` constant (26 in `src/`) | `crates/tektomancer-core/src/formats/mod.rs:24`, `crates/tektomancer-server/src/contract/mod.rs:31`, `crates/tektomancer-scene/src/sidecar.rs:32` |
| Per-crate README | 11 crates carry a `README.md` documenting their JSON schema or format | `crates/tektomancer-tactical/src/lib.rs:5`, `crates/tektomancer-scene/src/lib.rs:14` |
| `#[must_use]` | 1,780 uses in 442 files on pure functions and constructors | `crates/tektomancer-ids/src/hash.rs:48` |

## Typing

Rust edition 2021 for every crate via `version.workspace`/`edition.workspace` (`Cargo.toml:7`). Toolchain `stable` with `rustfmt` and `clippy` (`rust-toolchain.toml:2`); CI checks MSRV 1.96.1 (`.github/workflows/ci.yml:26`). All 23 crates and the root package set `[lints] workspace = true` (`Cargo.toml:128`, e.g. `crates/tektomancer-server/Cargo.toml:56`). Workspace lints (`Cargo.toml:50`):

```toml
[workspace.lints.rust]
unsafe_code = "deny"
missing_docs = "deny"
[workspace.lints.clippy]
all = { level = "deny", priority = -1 }
unwrap_used = "deny"
expect_used = "deny"
cast_possible_truncation = "warn"
cast_possible_wrap = "warn"
cast_sign_loss = "warn"
needless_pass_by_value = "warn"
semicolon_if_nothing_returned = "warn"
```

CI runs `cargo clippy --workspace --all-targets -- -D warnings` (`.github/workflows/ci.yml:38`), so the `warn` lints fail the build. No `clippy.toml`, `rustfmt.toml` or `.rustfmt.toml` exists; `cargo fmt --all --check` runs with defaults (`.github/workflows/ci.yml:37`). 13 of 22 library crates repeat `#![deny(unsafe_code)]` at the crate root (e.g. `crates/tektomancer-ids/src/lib.rs:20`); `tektomancer-society` also repeats `#![deny(missing_docs)]` (`crates/tektomancer-society/src/lib.rs:15`). 13 library roots, those with unit tests, carry `#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]` (e.g. `crates/tektomancer-gen/src/lib.rs`).

Escape hatches, lexical counts over the 985 `.rs` files under `crates/` (regex on source with `//` comments stripped; "production" = `src/` files whose path has no `test` segment, cut at the first `#[cfg(test)] mod … {`; 819 such files):

| Escape hatch / abstraction | All files | Production | Locations |
|---|---|---|---|
| `as` numeric casts | 3,131 | 2,577 (`tektomancer-tactical` 581, `tektomancer-gen` 527, `tektomancer-settle` 319) | `crates/tektomancer-art-import/src/cleanup.rs:27` |
| `#[allow(..)]` / `cfg_attr(.., allow(..))` | 462 | 414 (`tektomancer-tactical` 75, `tektomancer-fields` 61, `tektomancer-refine` 41) | `crates/tektomancer-art-import/src/cleanup.rs:5` |
| `.unwrap()` / `.expect(` | 1,687 | 9, all in `#[test]` functions | `crates/tektomancer-settle/src/output.rs` |
| `panic!`/`unreachable!`/`todo!`/`unimplemented!` | 17 | 4 (`tektomancer-render`, `unreachable!` in fallible-conversion closures) | `crates/tektomancer-render/src/atlas/palette.rs:67` |
| `unwrap_or*` fallbacks | — | 1,475 | `crates/tektomancer-art-import/src/cleanup.rs:58` |
| `unsafe` blocks | 0 | 0 | None found |
| `#[expect(..)]` | 0 | 0 | None found |
| Trait declarations | 19 | 19 | table below |

Lints most often allowed (attribute arguments): `cast_possible_truncation` 228, `cast_precision_loss` 184, `cast_sign_loss` 111, `cast_possible_wrap` 71, `unwrap_used` 42, `expect_used` 26, `too_many_arguments` 15, `missing_docs` 9.

Traits are few and serve as seams for sources and storage:

| Trait | Site | Role |
|---|---|---|
| `Wire`, `FixedRecord` | `crates/tektomancer-core/src/formats/hydrology.rs:115`, `crates/tektomancer-core/src/formats/hydrology/table.rs:48` | Fixed-width record codec |
| `SortBudget`, `RunFormat`, `IoMeter` | `crates/tektomancer-gen/src/hydrology/external_sort.rs:59`, `crates/tektomancer-gen/src/hydrology/external_sort.rs:87`, `crates/tektomancer-gen/src/hydrology/scratch.rs:56` | What the one external sorter and the scratch files need from a stage: its memory and disk budget, its row format, its I/O counters |
| `FlowStore`, `Store`, `RoutingStore` | `crates/tektomancer-gen/src/hydrology/fine_flow.rs:69`, `crates/tektomancer-gen/src/hydrology/hierarchy/rows.rs:156`, `crates/tektomancer-gen/src/hydrology/routing.rs:259` | Memory vs file-backed hydrology stores |
| `Source` | `crates/tektomancer-refine/src/source.rs:63` | World or synthetic cell data for refinement |
| `Terrain` (×3), `LandUseMap` | `crates/tektomancer-fields/src/input.rs:125`, `crates/tektomancer-midzoom/src/source.rs:29`, `crates/tektomancer-ways/src/input.rs:124`, `crates/tektomancer-fields/src/input.rs:35` | Terrain callbacks into the tactical crates |
| `RoadSurface`, `ClassRules` | `crates/tektomancer-fields/src/input.rs:172`, `crates/tektomancer-ways/src/input.rs:35` | What fields and ways add to the shared `RoadClass` |
| `Overlays` | `crates/tektomancer-blocks/src/overlays.rs:153` | Ways/fields/town overlay provider (society or demo) |
| `BandOverlay` | `crates/tektomancer-render/src/overlay.rs:18` | Hook painted over streamed overview bands and area rasters (the society overlay on exports) |
| `BlockSource` | `crates/tektomancer-server/src/tactical/block.rs:166` | Server's tactical block provider |
| `Element` | `crates/tektomancer-server/src/columnar.rs:114` | Columnar layer element encoding |

Trait objects: 149 `dyn ` occurrences outside test files (e.g. `&dyn Source` in `crates/tektomancer-refine/src/block.rs:200`). No `#[non_exhaustive]` anywhere. JSON Schema derives (`schemars`) sit behind an optional `schema` feature in product crates (106 `cfg_attr(feature = "schema", ..)`, e.g. `crates/tektomancer-ids/Cargo.toml:17`); `tektomancer-server` derives `JsonSchema` and `ts_rs::TS` unconditionally on its DTOs (`crates/tektomancer-server/src/tactical/tokens.rs:24`).

Viewer (shallow): `apps/viewer/tsconfig.app.json:10` sets `strict`, `noUncheckedIndexedAccess`, `exactOptionalPropertyTypes`; 2 `any`/ignore/eslint-disable hits across 56 `src` files. CI has a `viewer` job running `npm ci`, `npm run licences`, `typecheck`, `lint`, `npm test` and `build` on Node 26 (`.github/workflows/ci.yml:46`).

## Determinism and keyed hashing

No ambient randomness or wall clock reaches generated data. `Instant::now` appears only for timing logs and deadlines (`crates/tektomancer-server/src/tactical/routes.rs:67`, `crates/tektomancer-server/src/tactical/prefetch.rs:199`, `crates/tektomancer-refine/src/bin/tekto-refine.rs:115`, `crates/tektomancer-midzoom/src/bin/tekto-midzoom.rs:55`); no `thread_rng`, `rand::random`, `OsRng` or `SystemTime::now` in `src/`. Every random value is a pure function of the world seed and a key naming the decision, so draw order does not change output.

| Scheme | Construction | Users | Site |
|---|---|---|---|
| `tektomancer-core` stream | BLAKE3 over domain, seed, `SeedKey{tier, stage, x, y, attempt}` → ChaCha8 | `tektomancer-gen` (only `rand_chacha` user) | `crates/tektomancer-core/src/rng.rs:78`, `crates/tektomancer-core/src/rng.rs:94` |
| `tektomancer-ids::hash` | SplitMix64-finaliser chain over `(seed, tag, args…)`, `tag` = FNV-1a of a rule name | shared integer hash | `crates/tektomancer-ids/src/hash.rs:66`, `crates/tektomancer-ids/src/hash.rs:108` |
| `tektomancer-ids::digest`, `subseed` | BLAKE3 of concatenated parts; `subseed` uses derive-key context `"arda-ids subseed v1"` | `tektomancer-npc` streams, `NpcId::from_parts` | `crates/tektomancer-ids/src/hash.rs:122`, `crates/tektomancer-ids/src/hash.rs:138`, `crates/tektomancer-npc/src/rng.rs:57` |
| `hash2`, `hash3` | Fixed-arity forms of `tektomancer-ids::hash` over world coordinates; `tektomancer-wfc::hash` adds `Stream`, the draws inside one problem | tactical WFC, refine, midzoom detail | `crates/tektomancer-wfc/src/hash.rs:10`, `crates/tektomancer-refine/src/hash.rs:7` |
| `tektomancer-ids::SplitMix64` streams | One generator; each crate wraps it, seeded from its own keyed hash of `(seed, tag/domain, keys)` | `tektomancer-settle`, `tektomancer-society` (BLAKE3-keyed), `tektomancer-town`, `tektomancer-names`, `tektomancer-dungeon`, `tektomancer-tactical` placeholders | `crates/tektomancer-settle/src/rng.rs:7`, `crates/tektomancer-society/src/rng.rs:10`, `crates/tektomancer-town/src/rng.rs:33`, `crates/tektomancer-names/src/rng.rs:10`, `crates/tektomancer-dungeon/src/rng.rs:7`, `crates/tektomancer-tactical/src/placeholders/material.rs:17` |

Ordered collections: `BTreeMap`/`BTreeSet` 869 occurrences in 204 files; `HashMap`/`HashSet` 21 in 7 files (e.g. `crates/tektomancer-midzoom/src/cache.rs`, `crates/tektomancer-refine/src/region.rs`, `crates/tektomancer-gen/src/formation/arid.rs`). Tactical outputs hash at world square coordinates (`TacticalLayout::origin`, `crates/tektomancer-tactical/src/layout.rs:37`) so adjacent windows join.

## Error handling

Libraries return typed `Result`s built with `thiserror` (74 `derive(.. Error)` sites in 68 files; `#[from]` 102, `#[source]` 65, `#[error(transparent)]` 77). One error enum per product crate, 47 `pub enum *Error` inside `tektomancer-gen`, mostly per hydrology and orchestrator stage, rolled up into `GenError` at `crates/tektomancer-gen/src/orchestrator/error.rs:7`. `tektomancer-ids` has no error type. Embedded-data loaders map parse failures to a crate error naming the file (`crates/tektomancer-society/src/tables.rs:337`, `crates/tektomancer-npc/src/data/mod.rs:27`).

| Boundary | Mechanism | Site |
|---|---|---|
| HTTP | `ServerError` → `(StatusCode, code)` via `classify`; JSON `ApiError` body with stable `code`; absolute paths redacted from messages | `crates/tektomancer-server/src/error.rs:19`, `crates/tektomancer-server/src/error.rs:121`, `crates/tektomancer-server/src/error.rs:197` |
| `tekto` CLI | `anyhow::Result` with `.context(..)` | `crates/tektomancer-cli/src/main.rs:365`, `crates/tektomancer-cli/src/main.rs:267` |
| `tekto-town`, `tekto-settle`, `tekto-server` binaries | `fn main() -> ExitCode` | `crates/tektomancer-town/src/main.rs:257`, `crates/tektomancer-settle/src/main.rs:43`, `crates/tektomancer-server/src/main.rs:143` |
| `tektomancer-refine`, `tektomancer-midzoom` dev binaries | `Box<dyn std::error::Error>` | `crates/tektomancer-refine/src/bin/tekto-refine.rs:94`, `crates/tektomancer-midzoom/src/bin/tekto-midzoom.rs:44` |

Logging: no `log` or `tracing` crate. The server writes `eprintln!` lines for 5xx errors and per-request tactical timings (`crates/tektomancer-server/src/error.rs:233`, `crates/tektomancer-server/src/tactical/routes.rs:147`); CLIs print progress with `println!`. Panics remain possible on invariant-backed indexing; no panic-recovery boundary.

## Dependency injection

Plain arguments carry seeds, configs, input records and output paths; there is no container. Variation points are trait objects or generic parameters passed in by the caller (`&dyn Source` for refine, `Overlays` for `tektomancer-blocks::Pipeline` at `crates/tektomancer-blocks/src/pipeline.rs:68`, terrain callbacks for fields/ways/midzoom, store generics in `tektomancer-gen` hydrology). `tektomancer-blocks` ships two `Overlays` implementations: `SocietyOverlays` from world data and `DemoOverlays` from synthetic samples (`crates/tektomancer-blocks/src/society/mod.rs:91`, `crates/tektomancer-blocks/src/lib.rs:15`).

The server builds one `AppState` at startup (`crates/tektomancer-server/src/lib.rs:179`, `AppState::open` at `crates/tektomancer-server/src/lib.rs:209`) and hands it to every handler as `State<Arc<AppState>>`, aliased `Shared` per route module (`crates/tektomancer-server/src/routes.rs:20`). Process-wide statics hold only immutable embedded data parsed once (`OnceLock`, above).

## Rule citations in code

Code cites the normative scenario docs as `logic/NN §rule` in `//`, `///` and `//!` comments: 545 `logic/NN` mentions in 280 files, 330 with an explicit `§rule` (e.g. `crates/tektomancer-ids/src/hash.rs:1`, `crates/tektomancer-render/src/atlas/fine/relief.rs:1`, `crates/tektomancer-blocks/src/overlays/compose.rs:13`). Counts by chapter: 02 170, 01 66, 04 60, 16 53, 17 52, 09 39, 13 27, 10 21, 12 16, 08 13, 06 10, 11 7, 05 6, 14 6, 15 6, 03 4, 18 1. Other citation forms: goal numbers (`goals 42, 46`, 315 mentions, e.g. `crates/tektomancer-blocks/src/lib.rs:1`), integration adapters `A<n>` and invariants `I<n>` (`crates/tektomancer-ids/src/lib.rs:1`), `vocabulary.md` (`crates/tektomancer-ids/src/ids.rs:1`) and `code-prefs.md` §Q (16 mentions, `crates/tektomancer-core/src/coords.rs:4`). `vocabulary.md`, `code-prefs.md` and `docs/goal-prompts/` are not tracked in the repository; only `docs/capstone/` is.

## Data files

Embedded at compile time with `include_str!`/`include_bytes!` and parsed on first use; nothing is read from disk at runtime.

| Crate | Files | Loader |
|---|---|---|
| `tektomancer-npc` | `data/srd/{races,classes,spellcasting,spells,stat_blocks,equipment,languages}.json` (SRD 5.1, provenance in `data/srd/SOURCE.md`), `data/content/{personality,occupations,cultures,tiers,backgrounds}.json` | `crates/tektomancer-npc/src/data/mod.rs:45` |
| `tektomancer-society` | `data/{goods,politics,factions,roles,history,hooks,names}.json`, cross-checked by `Tables::check` | `crates/tektomancer-society/src/tables.rs:347` |
| `tektomancer-server` | `mappings/{identity,5e-srd-monster}.json` (NPC sheet mappings) | `crates/tektomancer-server/src/sheet_map/mod.rs:10` |
| `tektomancer-settle` | `assets/fonts/NotoSerif*.ttf` | `crates/tektomancer-settle/src/render/font.rs:14` |
| `tektomancer-names` | `src/blocklist.txt` | `crates/tektomancer-names/src/filter.rs:11` |
| `tektomancer-gen` | `src/area/mfd-p11-q32.bin` (precomputed flow table) | `crates/tektomancer-gen/src/area/mfd.rs:16` |
| `tektomancer-render` | `src/coverage_fixtures.json`, `src/overview/fixtures/*.json` (test fixtures) | `crates/tektomancer-render/src/channel_geometry/tests.rs` |

## Test layout

| Kind | Convention | Site |
|---|---|---|
| Unit tests | `#[cfg(test)] mod tests;` in a sibling `tests.rs` or `<name>_tests.rs`, or inline `mod tests { .. }` | `crates/tektomancer-gen/src/formation/arid_tests.rs`, `crates/tektomancer-server/src/sheet_map/tests.rs` |
| Integration tests | One program per crate: `crates/<crate>/tests/it/main.rs` with modules, or `tests/it.rs`; shared helpers in `tests/support/` | `crates/tektomancer-town/tests/it/main.rs`, `tests/support/world.rs` |
| Workspace tests | Root package `tektomancer-workspace-tests` (lib `tests/empty_lib.rs`) has one program, `golden_world`, with the modules `arid_recipe7` and `e2e_village` | `Cargo.toml` |
| Golden fingerprints | Root: `tests/golden/*.txt`, rewritten with `TEKTOMANCER_BLESS=1`. Crates: `crates/<crate>/tests/golden/*.txt` digests, rewritten with `TEKTOMANCER_BLESS_GOLDEN=1` | `tests/golden_world.rs`, `tests/support/golden.rs` |
| Committed schemas | `bindings/schema/*.json` (148 files under `bindings/`) checked fresh; rewrite with `TEKTOMANCER_BLESS_BINDINGS=1` | `crates/tektomancer-server/src/schema/tests.rs:35` |
| World-backed tests | Shared worlds in `target/test-worlds`; `TEKTOMANCER_TEST_WORLDS=<dir>` names another parent directory | `tests/support/world.rs`, `tests/support/society.rs` |
| Shared fixtures | Built on first use under a file lock, stamped with a fingerprint of the code and data of the crate that makes it and all it uses, and rebuilt when stale | `tests/support/world.rs` |
| Release gates | `#[ignore]`d tests named `gate_*`, run by `tools/release-gates.sh` | `tests/support/gate.rs` |
| Mocks | None; temp directories are the substitute (`Temp`) | `tests/support/temp.rs` |
| Test profile | `[profile.test] opt-level = 2` | `Cargo.toml:68` |

No `proptest`, `quickcheck` or `insta` dependency. `tools/test.sh` tests the crates a change touches and the crates that depend on them. CI runs `cargo test --workspace --all-features --no-fail-fast` on Linux, macOS and Windows (`.github/workflows/ci.yml:8`, `.github/workflows/ci.yml:17`).

## Supply chain

`deny.toml` allows MIT, MIT-0, Apache-2.0 (and LLVM exception), CC0-1.0, Unicode-3.0, BSD-3-Clause, BSD-2-Clause, ISC, Zlib (`deny.toml:6`; BSD-2-Clause and ISC mirror the viewer npm runtime policy `apps/viewer/licence-policy.json`, no crate needs them yet, `deny.toml:2`); `multiple-versions = "warn"` (`deny.toml:10`); yanked crates denied with one ignored advisory, `RUSTSEC-2026-0192` (ttf-parser unmaintained, `deny.toml:21`); unknown registries and git sources denied (`deny.toml:25`). CI runs `cargo-deny-action` v2.1.1, pinned to a commit SHA (`.github/workflows/ci.yml:44`); every action in `ci.yml` is SHA-pinned. Shared dependency versions live in `[workspace.dependencies]` (`Cargo.toml:11`); `tektomancer-server` and the root dev-dependencies pin axum/tokio/hyper directly (`crates/tektomancer-server/Cargo.toml:32`).

## Changelog fragments

Each change adds `docs/capstone/changelog.d/YYYY-MM-DD-<slug>.md`; writing runs on `main` fold them into `docs/capstone/changelog.md` newest-first as `## YYYY-MM-DD - <title>` (some slugs carry a stage prefix: `groom-`, `plan-`, `implement-`, `map-`). A fragment opens `# YYYY-MM-DD — <title>` and lists bullets prefixed by the touched crate or tool, then `Why`, `After (MICRO 42)` and `Tests` bullets (folded entry: `docs/capstone/changelog.md:45`). `docs/capstone/changelog/` holds older dated entries. User-facing release notes are in the root `CHANGELOG.md`, one `## <version> — <date>` section per release, pointing at the ledger (`CHANGELOG.md:4`, `CHANGELOG.md:7`).
