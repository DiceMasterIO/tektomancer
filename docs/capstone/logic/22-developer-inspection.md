---
generated_at_commit: b6cae7350f6b
generated_date: 2026-10-13
capstone_version: 7.0.1
content_hash: d0bdce330c8c
paths_covered:
  - ":(top)crates/tektomancer-settle/src/main.rs"
  - ":(top)crates/tektomancer-settle/src/render/**"
  - ":(top)crates/tektomancer-settle/src/output.rs"
  - ":(top)crates/tektomancer-settle/src/error.rs"
  - ":(top)crates/tektomancer-settle/tests/it/**"
  - ":(top)crates/tektomancer-render/src/quality.rs"
  - ":(top)crates/tektomancer-town/src/main.rs"
  - ":(top)crates/tektomancer-town/src/samples.rs"
  - ":(top)crates/tektomancer-town/src/error.rs"
  - ":(top)crates/tektomancer-town/src/render.rs"
  - ":(top)crates/tektomancer-town/src/block/mod.rs"
  - ":(top)crates/tektomancer-town/src/block/fallback.rs"
  - ":(top)crates/tektomancer-town/src/plan/check.rs"
  - ":(top)crates/tektomancer-town/src/plan/spec.rs"
  - ":(top)crates/tektomancer-town/src/plan/types.rs"
  - ":(top)crates/tektomancer-town/tests/it/**"
  - ":(top)crates/tektomancer-tactical/src/compose/mod.rs"
  - ":(top)crates/tektomancer-tactical/src/raster.rs"
  - ":(top)crates/tektomancer-tactical/src/library_stack.rs"
  - ":(top)crates/tektomancer-refine/src/bin/tektomancer-refine.rs"
  - ":(top)crates/tektomancer-refine/src/world_source.rs"
  - ":(top)crates/tektomancer-refine/src/source.rs"
  - ":(top)crates/tektomancer-server/src/tactical/world_routes.rs"
  - ":(top)crates/tektomancer-server/src/tactical/library_dto.rs"
  - ":(top)crates/tektomancer-server/src/tactical/routes.rs"
  - ":(top)crates/tektomancer-server/tests/it/**"
  - ":(top)crates/tektomancer-refine/src/coastwet.rs"
  - ":(top)crates/tektomancer-refine/tests/it/**"
  - ":(top)crates/tektomancer-tactical/src/compose/light_los.rs"
---

# 22 — Developer inspection: debug renders, statistics and summaries

> Descriptive extraction of current behavior at commit 022ce7cb5707, not a normative design. It owns the developer and debug entry points whose generation rules belong to other scenarios: `tektomancer-settle render`, `tektomancer-town render|block|info|export`, `tektomancer-refine stats`, `tektomancer-refine survey` and `tektomancer-refine coastwet`, and `GET /v1/tactical/library`. Settlement generation is [08](08-settlements-roads-realms.md), tactical refinement and `tektomancer-refine render` are [09](09-tactical-refinement.md), town planning and blocks are [10](10-town-layout.md), library validation and composition are [11](11-tactical-art-compositor.md), the service is [16](16-service-api.md).

Rule names below are descriptive labels for observed behavior; code may cite them as `// logic/22 §<rule>`.

## Trigger & preconditions

| Entry point | Defined at | Arguments (default) | Reads | Writes |
|---|---|---|---|---|
| `tektomancer-settle render --world <dir> --out <png> [--quality N] [--full-frame]` | `crates/tektomancer-settle/src/main.rs:26-39`, handler `crates/tektomancer-settle/src/render/mod.rs:148` | `quality` 2048 (`main.rs:34`), `full_frame` false (`main.rs:37-38`) | world via `tektomancer::World::load` (`render/mod.rs:148`); `society/landuse.bin`, `realms.bin`, `settlements.json`, `roads.json`, `realms.json`, `names.json`, and `gazetteer.json` when the file exists (`render/mod.rs:114-138`, gazetteer `:129-133`) | one RGB PNG at `--out`; a scratch directory under the system temp dir, removed (`render/mod.rs:150-154`) |
| `tektomancer-town render --site <name> --out <png> [--seed N] [--px N]` | `crates/tektomancer-town/src/main.rs:26-39`, handler `main.rs:168-189` | `seed` 42, `px` 0 = auto (`main.rs:34-38`) | built-in sample site (`main.rs:99-102`) | plan overview PNG |
| `tektomancer-town block --site <name> [--window x,y,w,h] [--focus what] [--size N] --out <png> [--library spec] [--seed N] [--ppsq N] [--grid] [--json path]` | `main.rs:41-75`, handler `main.rs:190-240` | `size` 64, `library` `assets/tactical/placeholder`, `seed` 42, `ppsq` 48, `grid` false (`main.rs:53-71`) | sample site; tactical library or `top:…:bottom` stack (`main.rs:209`) | tactical block PNG; optional canonical block JSON (`main.rs:236-238`) |
| `tektomancer-town info --site <name> [--seed N]` | `main.rs:77-84`, handler `main.rs:241-253` | `seed` 42 | sample site | stdout only |
| `tektomancer-town export --site <name> --out <dir> [--seed N]` | `main.rs:86-96`, handler `main.rs:254-260` | `seed` 42 | sample site | `<dir>/<site>-plan.json`, `<dir>/<site>-buildings.json` (`main.rs:256-258`) |
| `tektomancer-refine stats --world <dir> --cell gx,gy` | `crates/tektomancer-refine/src/bin/tektomancer-refine.rs:43-50`, handler `tektomancer-refine.rs:143-195` | none | world via `tektomancer::World::load` and `WorldSource::new` (`tektomancer-refine.rs:144-145`) | stdout only |
| `tektomancer-refine coastwet --world <dir> [--stride N]` | `crates/tektomancer-refine/src/bin/tektomancer-refine.rs:51-59`, handler `tektomancer-refine.rs:196-201` | `stride` 16 (`tektomancer-refine.rs:56-57`) | world via `tektomancer::World::load` and `WorldSource::new` (`tektomancer-refine.rs:197-198`) | stdout only (pretty JSON) |
| `tektomancer-refine survey --world <dir>` | `tektomancer-refine.rs:61-65`, handler `tektomancer-refine.rs:202-206`, `tektomancer_refine_survey` `tektomancer-refine.rs:211-292` | none | world | stdout only |
| `GET /v1/tactical/library` | route `crates/tektomancer-server/src/tactical/routes.rs:53`, handler `crates/tektomancer-server/src/tactical/world_routes.rs:297-302` | none (no query parameters read) | the `Library` loaded at server start (`crates/tektomancer-server/src/tactical/mod.rs:200`, accessor `mod.rs:255`) | JSON response; one stderr log line |

Not claimed here: `tektomancer-settle generate` (08), `tektomancer-refine render` (09 names it as its debug tool, `09-tactical-refinement.md:214`).

- D1 Authority: every CLI entry point runs with the invoking user's filesystem rights; no role or grant check exists in `crates/tektomancer-settle/src/main.rs`, `crates/tektomancer-town/src/main.rs` or `crates/tektomancer-refine/src/bin/tektomancer-refine.rs`. `GET /v1/tactical/library` has no authentication, as for every v1 route (16, `16-service-api.md:27`).
- D2 Preconditions:
  - `tektomancer-settle render` requires a loadable world and an existing `society/` from `tektomancer-settle generate` (08). Society presence is not checked before the overview is rendered: `Society::read` runs after the export (`render/mod.rs:152-156`).
  - `tektomancer-town` requires no input files; sites are compiled in (`crates/tektomancer-town/src/samples.rs:17-29`). `block` also requires a library that loads and validates (11 §validator) through `Library::load_stack` (`crates/tektomancer-tactical/src/library_stack.rs:95-111`).
  - `tektomancer-refine stats|survey|coastwet` require a loadable world. `society/` is not read: `WorldSource::wrap` reads the manifest, the optional fine terrain layer and the optional shore layer (`World::shore`, `terrain/shore.bin`) only (`crates/tektomancer-refine/src/world_source.rs:84-95`).
  - `GET /v1/tactical/library` requires a running server, whose start already required a validated library (16 Trigger & preconditions).

## Rules

### §insp-settle-overlay

`tektomancer-settle render` composes the 08 society files over the world's Atlas-style overview.

- Order: load world (`render/mod.rs:148`) → validate quality (`render/mod.rs:149`) → create scratch dir (`render/mod.rs:150`) → `tektomancer::export_overview_with_quality_and_style(.., MapStyle::Atlas)` into it (`render/mod.rs:151-152`) → decode the PNG to RGB (`render/mod.rs:153`, `decode` `render/mod.rs:263-288`, grey and grey-alpha expanded to RGB at `render/mod.rs:278-281`) → remove the scratch dir, result ignored (`render/mod.rs:154`) → `Society::read` (`render/mod.rs:156`) → `draw` (`render/mod.rs:157`) → create `--out`'s parent (`render/mod.rs:158-160`) → `encode` as 8-bit RGB (`render/mod.rs:290-302`).
- `draw` runs `guard::check` first (`render/mod.rs:207`), then crops to the page unless `--full-frame` (`render/mod.rs:210-229`), then paints the layers in a fixed order: land use, realm tints, realm borders, roads (`layers::roads`, re-exported from `roadlayer.rs`, `render/mod.rs:245`), page furniture placement, settlements, features, labels, natural-feature labels from `gazetteer.json` (`text::features`, `render/mod.rs:257`; absent file: nothing painted), title furniture (`render/mod.rs:241-259`). `text::features` lays out every gazetteer item that is neither a river nor a settlement with `tilelabels::Labeler` around the boxes the earlier labels took, and paints halo then text (`crates/tektomancer-settle/src/render/text.rs:185-224`).
- Scale: `s = (fw / 2048).clamp(0.4, 8.0)` where `fw` is the full overview width (`render/mod.rs:239`). Metres map to page pixels by `m · fw / (gw · 100) − ox` (`render/mod.rs:67-72`); a 100 m cell is the unit (`gw`, `gh` in cells).
- Page crop (`page`, `render/mod.rs:166-197`): the bounding box of cells with `realm_map != 0`, plus a margin of `60 · s` px, widened by `470 · s` px toward the side with more sea for the legend (`render/mod.rs:181-188`). No realm cell → the whole overview (`render/mod.rs:175-177`).
- Title: subtitle from realm names ("An unclaimed land", "The realm of X", "The realms of A, B and C"), a note with the seed, the size in km and settlement counts by tier (`crates/tektomancer-settle/src/render/text.rs:230-247`).
- Shallow: the drawing internals of `layers.rs` (land-use tones in `land_tone`, `layers.rs:45`), `roadlayer.rs` (road styles and painting, split out of `layers.rs`), `labels.rs` (greedy label placer), `furniture.rs`, `font.rs`, `mask.rs` and `text.rs` beyond `title` and `features` are not inventoried. `band.rs` (`SocietyBandOverlay`, strip-wise painting for the exports) and `tilelabels.rs` (label layout shared with the tile pyramid, also used by `text::features`) serve the exports and the server; their rules are logic/17; their behavior is summarised only by the module doc `render/mod.rs:1-12`.

### §insp-settle-guard

Inputs `draw` would index or scale are refused before drawing (`crates/tektomancer-settle/src/render/guard.rs:23-50`):

| Check | Error reason |
|---|---|
| `gw · gh` overflows `usize` | `grid size` (`guard.rs:25`) |
| grid empty, or `codes`/`realm_map` length ≠ `gw · gh` | `rasters are empty or of different sizes` (`guard.rs:26-28`) |
| any settlement position, road segment point, crossing or pass outside `[0, gw·100] × [0, gh·100]` metres | `a position lies off the world` (`guard.rs:29-48`) |

`Society::read` separately refuses a `realms.bin` whose size differs from `landuse.bin` (`render/mod.rs:118-123`). Rasters are bounded to `MAX_RASTER_CELLS = 2^28` cells and checked for magic, `FORMAT_VERSION` 1 and exact payload length (`crates/tektomancer-settle/src/output.rs:185-224`). JSON files are deserialised by serde only (`output.rs:154-160`): their `format_version` field is read but not compared. No check compares the society grid size with the loaded world's dimensions (`render/mod.rs:147-162`).

The scratch directory is `tektomancer-settle-render-<pid>-<k>` for `k` in `0..64`, created with `create_dir` so an existing path or planted symlink is skipped (`guard.rs:58-75`).

### §insp-settle-quality

`--quality` is a clap `u32` (`main.rs:37-38`), so a `K` suffix or a negative number fails argument parsing. The value is validated by `tektomancer::ImageQuality::new`: accepted range `512..=32768` (`crates/tektomancer-render/src/quality.rs:10-27`); outside it the error is mapped to `SettleError::Png` (`render/mod.rs:149`). The overview long edge equals the quality; the short edge is rounded to the nearest pixel (`quality.rs:41-56`, area grid limited to 1–78 areas per side at `quality.rs:46`).

### §insp-town-sites

`tektomancer-town` plans only the four compiled-in sample sites: `aldermere` (Town, `samples.rs:153`), `thornby` (Village, `samples.rs:219`), `highcrag` (Town, `samples.rs:257`), `saltwick` (Hamlet, `samples.rs:299`); names in `samples::NAMES` (`samples.rs:17`). Lookup is an exact, case-sensitive match (`samples.rs:21-29`); any other name is `TownError::UnknownSite` (`main.rs:100`). Every subcommand plans through `plan_for` → `tektomancer_town::generate(&site, &terrain, seed)` (`main.rs:99-102`); the planning rules are 10's.

### §insp-town-window

`tektomancer-town block` picks the window in this precedence (`main.rs:203-207`):

1. `--window x,y,w,h` (plan-relative squares) wins whenever present, `--focus` is then ignored. Parsing splits on `,`, trims, and silently drops components that fail to parse as `i64` (`main.rs:118`); exactly four surviving numbers are required, else `TownError::Window("`…` is not x,y,w,h")` (`main.rs:119-121`). The plan origin is added to `x`, `y` (`main.rs:122-128`, origin `crates/tektomancer-town/src/plan/types.rs:426-428`).
2. `--focus` centres a `size × size` window (`x − size/2`, integer division) on a point of interest (`main.rs:132-164`):

| `--focus` | Point |
|---|---|
| `market` | square of `plan.focal.market` (`main.rs:142`) |
| `river` | square of `plan.focal.feature` (`main.rs:143`) |
| `inn` | first `Inn`, else first `Tavern`, rect midpoint (`main.rs:144`) |
| `temple` | first `Temple`, else first `Shrine` (`main.rs:145-147`) |
| `smithy` | first `Smithy` (`main.rs:148`) |
| `gate` | first gate of the wall (`main.rs:151-155`) |
| `building:<n>` | building id `n` (`main.rs:156-160`; lookup by index `n − 1`, `types.rs:380-383`) |
| anything else, or no match | `TownError::Window("nothing to focus on for `…`")` (`main.rs:162-163`) |

3. Neither flag → `focus market` (`main.rs:206`).

`block::generate` refuses `w` or `h` outside `1..=MAX_WINDOW` (1024) (`crates/tektomancer-town/src/block/mod.rs:138`, `block/mod.rs:198-203`); so `--size` ≤ 0 or > 1024 fails there. The window's position is not checked against the plan extent in `main.rs` or `generate_with` (`block/mod.rs:197-203`).

### §insp-town-block-render

After the window: `block::generate` (10) (`main.rs:203`) → `Library::load_stack(--library)` (`main.rs:204`) → `fallback::resolve(&blk, &lib, plan.seed)` replaces every ground key, wall kit, prop and tag query the library lacks by its nearest relative and records each substitution, sorted (`crates/tektomancer-town/src/block/fallback.rs:1-9`, `fallback.rs:148-153`, `fallback.rs:178`) → `tektomancer_tactical::render` with `lighting: true` and the plan seed (`main.rs:206-211`; composition is 11's). `render` refuses `ppsq` outside `8..=1024` (`crates/tektomancer-tactical/src/compose/mod.rs:186-190`) and canvases over the memory ceiling (`compose/mod.rs:457-469`).

Printed (`main.rs:220-230`): `block X,Y WxH (plan-relative x,y): B buildings, W walls, P props, L lights`, counted on the canonical block before fallback; then one `fallback <kind> <wanted> -> <used> ×<count>` line per substitution. `--json` writes `blk.to_json()`, the canonical block and sidecar before fallback, not the resolved layout that was rendered (`main.rs:231-233`, `block/mod.rs:537-539`).

### §insp-town-overview

`tektomancer-town render` prints `check::summary` (`main.rs:170`), then draws `render::plan_png(&plan, px)` (`main.rs:182`). `px = 0` selects `auto_px(&plan, 1600)`: `ceil(1600 / long edge of the built extent with a 48-square margin)`, clamped to `2..=12` (`crates/tektomancer-town/src/render.rs:201-205`). An explicit `--px` has no upper bound; `plan_png` uses `px.max(1)` (`render.rs:208`) and allocates `w · h · 4` bytes through `Rgba::new` without a ceiling (`render.rs:210-211`, `crates/tektomancer-tactical/src/raster.rs:55-60`). Shallow: the colouring inside `plan_png` (`render.rs:206` onward) is not inventoried.

### §insp-town-summary

`check::summary` (`crates/tektomancer-town/src/plan/check.rs:130-144`) is one line: `<name>: S streets, P plots (median frontage F m), B buildings, G gates, O overlaps, U unreachable`. Median frontage is element `len/2` of `frontages` (0.0 when empty) (`check.rs:131-132`). `overlaps` (`check.rs:12`) and `unreachable` (`check.rs:69`) are counted and printed only; a non-zero count does not change the exit status.

`tektomancer-town info` adds (`main.rs:243-252`): `grid origin X,Y size WxH squares` (`types.rs:408-416`), one `  <function key> <n>` line per function from `built_mix`, which counts non-ancillary buildings in `BuildingFunction` order (`check.rs:120-126`), and one `note: …` line per `plan.notes` entry.

### §insp-town-export

`tektomancer-town export` writes `<out>/<site>-plan.json` from `TownPlan::to_json` (pretty JSON, grid excluded per its doc, `types.rs:385-391`), then `<out>/<site>-buildings.json` from `spec::specs` (`crates/tektomancer-town/src/plan/spec.rs:34`; field mapping is 10 §town-building-spec). `<site>` in the file name is always one of the four sample names (§insp-town-sites). Writes create parent directories and use plain `std::fs::write` (`main.rs:104-115`).

### §insp-refine-stats

`tektomancer-refine stats` (`tektomancer-refine.rs:143-195`):

1. `--cell` parsed by `parse_pair(.., ',')`: split at the first separator, both halves trimmed and parsed as `i64`; failure is a `String` error (`tektomancer-refine.rs:68-75`).
2. Times three refinements with `std::time::Instant`: `refine` cold (loads caches), `refine` warm, and `refine_window(gx·64+16, gy·64+16, 32, 32)` (a centred quarter block) (`tektomancer-refine.rs:147-155`). Refinement itself is 09.
3. Prints, in order: the three timings in ms (`tektomancer-refine.rs:156-158`); `cell gx,gy: relaxed R attempts A repairs N items I <warm ms>` (`tektomancer-refine.rs:163-169`); a `BTreeMap` of ground key → square count (`tektomancer-refine.rs:159-162,170`); a `BTreeMap` of `(asset, Debug(kind))` → item count (`tektomancer-refine.rs:171-177`); an 11-bin histogram of shape `hollow` over `-1..1` by 0.2, bin `round((hollow + 1) · 5)` clamped to `0..=10`, and the count of squares with `talus > 0.3`, computed from a fresh `Ctx::gather` → `physical` over an 80-square window at `(gx·64 − 8, gy·64 − 8)` → `slopes` → `shapes` over the 64-square block (`tektomancer-refine.rs:178-192`); the `Debug` form of the world cell (`tektomancer-refine.rs:193`); `tiles <TILE_COUNT>` (`tektomancer-refine.rs:194`).

### §insp-refine-coastwet

`tektomancer-refine coastwet` prints `serde_json::to_string_pretty(&tektomancer_refine::coastwet::measure(&src, stride)?)` (`tektomancer-refine.rs:196-201`; `crates/tektomancer-refine/src/coastwet.rs:282`). `stride` is clamped to at least 1 (`coastwet.rs:283`). The report is a `Report` (`coastwet.rs:90-106`): `seed`, `cells`, `has_shore_layer` (`Source::has_shore`), `stride`, `groups`, `coast_class_pct`, `strip`.

- Land sampling: one cell in every `stride` columns and rows, land cells only (`coastwet.rs:286-313`). Each cell counts into `all`, one climate band by mean annual temperature (`cold` < 5 °C, `cool` < 11 °C, `warm`) and `temperate_lowland` (5–18 °C and height under 300 m) (`coastwet.rs:28-34,189-201`). Per group: share with `marshy`, coast strip, `arid`, `alpine` above 0.5, share at or above each wetness level 0.5–0.9, the strongest prior ground, and the mean share of the prior's weight per ground (`Group`, `coastwet.rs:37-58`).
- Pools: on cells where `(x / stride + y / stride)` is even, the block's pool sites and `pools::pool` probes on an 8-square lattice (`POOL_STEP`) are tallied (`sample_block`, `coastwet.rs:203-242`); reported as pools per km² of wet cells and the share of probes inside a pool for wet cells and for cells that are not marsh (`PoolStats`, `coastwet.rs:60-74`).
- Coast cells: a sea-touching land cell is sampled when `hash2(seed, 0xC0A5, x, y)` is a multiple of `stride` (about one in `stride`), classed by the saved shore class (`none`, `sand_beach`, `shingle_beach`, `cliff`, `rocky_shore`, `salt_marsh`, `tidal_flat`, `estuary`) or `unclassified` when the world has no shore layer (`class_name`, `coastwet.rs:175-186`; loop `coastwet.rs:319-362`). `strip` gives per class the cell count, mean strip width in cells (walk inland up to `WALK_MAX` = 8 while the coast strip stays above 0.5 and the class stays the same, `strip_width`, `coastwet.rs:244-280`), the width histogram and the share whose strongest prior ground is sand.
- Determinism: a fixed stride over cell coordinates and a seed-keyed hash, no clock; one world and one stride give the same bytes (module doc `coastwet.rs:7-8`). Percentages are rounded to three decimals (`pct`, `coastwet.rs:126-132`). The statistics are pinned as digests (`crates/tektomancer-refine/tests/it/pinned.rs`).

### §insp-refine-survey

`tektomancer-refine survey` (`tektomancer-refine.rs:211-292`) lists candidate cells for nine terrain types: `river`, `forest_edge`, `lake_shore`, `sea_coast`, `scree`, `marsh`, `high_meadow`, `pasture`, `stream_valley` (`tektomancer-refine.rs:214-224`).

- Scan: every second cell, `x` in `2..w−2`, `y` in `2..h−2` with step 2, row-major (`tektomancer-refine.rs:226-227`), reading the cell and its 8 neighbours (`tektomancer-refine.rs:229-237`). Slope is `slope_milli_deg / 1000` degrees; temperature `raw / 100` °C (`tektomancer-refine.rs:239-240`).
- Predicates (`tektomancer-refine.rs:252-269`), with `fd` = `forest_density`, `lake`/`sea` = neighbours of that terrain:

| Type | Predicate |
|---|---|
| `river` | land, `watercourse_width_dm ≥ 60`, slope < 6, cover ≠ Marsh, no lake or sea neighbour |
| `forest_edge` | land, slope < 12, and either (a neighbour with fd > 160 and a land neighbour with fd < 40 and own fd in `50..200`) or (cover Forest, fd > 120, 2–5 grass neighbours with fd < 60) |
| `lake_shore` | 1–7 lake neighbours, slope < 15 |
| `sea_coast` | 1–7 sea neighbours, slope < 15 |
| `scree` | land, cover Rock, slope in `28..42` |
| `marsh` | land, cover Marsh, ≥ 5 marsh neighbours |
| `high_meadow` | land, cover Grass, temperature < 5, fd < 60 |
| `pasture` | land, cover Grass, temperature > 8, slope < 4, fd < 40 |
| `stream_valley` | land, `watercourse_order` 1–2, slope > 6 |

- At most 40 candidates per type, first found in scan order (`tektomancer-refine.rs:270-273`).
- Report: per type, each candidate is refined (09) and printed as `(x,y) wet W% trees T`, where `W = squares with depth_ft > 0 · 100 / 4096` (integer division) and `T` = items of kind `TreeLarge` (`tektomancer-refine.rs:277-290`). One line per type, `name: ` followed by `; `-joined entries; a type with no candidate prints an empty list.

### §insp-library-summary

`GET /v1/tactical/library` returns `summarise(state.tactical.library())` as JSON (`world_routes.rs:371-376`; `crates/tektomancer-server/src/tactical/library_dto.rs:81-146`). DTO `TacticalLibraryDto` (`library_dto.rs:11-25`):

| Field | Source |
|---|---|
| `library`, `library_version`, `pixels_per_square` | catalogue header (`library_dto.rs:125-127`) |
| `grounds[]` `{key, variants, water}` | one entry per distinct `asset.ground` key, `BTreeMap` order; `variants` = number of catalogue assets carrying that key; `water` = any of them has class `water` (`library_dto.rs:88-92,128-135`) |
| `wall_kits[]` `{kit, roles}` | one entry per `asset.wall.kit`, `BTreeMap` order; roles sorted and de-duplicated (`library_dto.rs:93-95,136-143`) |
| `assets[]` | assets whose class is `prop` or `vegetation` only (`library_dto.rs:96`); `tags` = `key:value` strings from `biome`, `culture`, `wealth`, `function`, `free`, sorted (`library_dto.rs:97-108`); sorted by `id` with a stable sort (`library_dto.rs:123`) |

Enum fields (`class`, `layer`, `cover`, wall `role`) are rendered through `word`, which serialises to JSON and takes the string, or `""` if the value does not serialise to a string (`library_dto.rs:72-77`). The DTO has TS and JSON-schema bindings (`crates/tektomancer-server/src/bindings.rs:24`).

## Steps

`tektomancer-settle render`: §insp-settle-quality → §insp-settle-overlay (load, export, decode) → §insp-settle-guard → draw → encode → print `wrote <out>` (`main.rs:64-66`).

`tektomancer-town <cmd>`: parse → §insp-town-sites (plan) → per subcommand:
- `render`: print summary → create parent dir (`main.rs:176-181`) → §insp-town-overview → write PNG → print `wrote <out>` (`main.rs:188`).
- `block`: §insp-town-window → block → library → fallback → render → create parent dir (`main.rs:217-222`) → write PNG (`main.rs:223`) → print block line and fallbacks → optional JSON → print `wrote <out>` (`main.rs:239`).
- `info`: §insp-town-summary.
- `export`: §insp-town-export → print `wrote <dir>` (`main.rs:259`).

`tektomancer-refine stats`: load world (`tektomancer-refine.rs:144`) → `WorldSource::new` (`tektomancer-refine.rs:145`) → parse cell (`tektomancer-refine.rs:146`) → §insp-refine-stats.

`tektomancer-refine survey`: load world → `WorldSource::new` → §insp-refine-survey (`tektomancer-refine.rs:203-205`).

`tektomancer-refine coastwet`: load world → `WorldSource::new` → `coastwet::measure` → print JSON (§insp-refine-coastwet; `tektomancer-refine.rs:196-201`).

`GET /v1/tactical/library`: route match → `summarise` on the async handler (not through `blocking`) → `log("library", "-", Hit::Hit, 0, start)` writes `tektomancer-server tactical library - cache=hit bytes=0 <ms> ms` to stderr (`world_routes.rs:374`, `crates/tektomancer-server/src/tactical/routes.rs:147-155`) → `Json(body).into_response()` (`world_routes.rs:375`).

## Branches

- `tektomancer-settle render --full-frame`: page = whole overview, no crop (`render/mod.rs:210-211`); otherwise §insp-settle-overlay page crop, which also degrades to the whole overview when no cell has a realm (`render/mod.rs:175-177`).
- `tektomancer-town block` window source: `--window` > `--focus` > `market` (§insp-town-window).
- `tektomancer-town block --library`: one directory → `Library::load`; a `:`-separated stack of several → each layer loaded with every rule except `wall_kit`, then the merged stack validated (`library_stack.rs:95-111,119-125`); an empty spec → `TacticalError::Options("empty library stack …")` (`library_stack.rs:98-101`).
- `tektomancer-town block --grid`: draws the square grid through `RenderOptions.grid` (`main.rs:206-210`).
- `tektomancer-town block --json`: writes the JSON after the PNG (`main.rs:218,231-233`).
- `tektomancer-town render --px 0` vs explicit: §insp-town-overview.
- `tektomancer-refine stats|survey`: out-of-world coordinates are not a branch; `Source::clamp` clamps cell reads to `[0, w−1] × [0, h−1]` (`crates/tektomancer-refine/src/source.rs:166-169`, used by `split` `world_source.rs:112-126`), so an off-world `--cell` refines from edge-cell data without an error.
- `tektomancer-refine survey` on a world with fewer than 5 cells on a side: the scan ranges are empty (`i64` arithmetic, `world_source.rs:87-90,186-188`) and every type prints an empty list.
- D6 limits at the boundary: `--quality 512` and `32768` accepted, 511 and 32769 refused (`quality.rs:22`); `tektomancer-town block` window edge 1 and 1024 accepted, 0 and 1025 refused (`block/mod.rs:198`); `--ppsq 8` and `1024` accepted (`compose/mod.rs:331`); survey keeps the 40th candidate and drops the 41st (`tektomancer-refine.rs:271`).

## Unhappy paths

| Entry point | Failure | Handling | Pointer |
|---|---|---|---|
| all three CLIs | unknown subcommand, missing required flag, non-integer value for an integer flag | clap usage error on stderr, exit 2 (clap_builder `USAGE_CODE`) | `main.rs:43` (settle), `main.rs:261` (town), `tektomancer-refine.rs:95` |
| `tektomancer-settle render` | world fails to load | `SettleError::Load`, exit 1 | `render/mod.rs:148`, `main.rs:68-74` |
| | quality out of range | `SettleError::Png`, exit 1 | `render/mod.rs:149` |
| | 64 scratch names all taken | `SettleError::Io` | `guard.rs:58-75` |
| | overview export fails | `SettleError::Export`; scratch dir still removed | `render/mod.rs:152-154` |
| | `society/` missing, truncated, wrong magic or version, oversized raster, malformed JSON | `SettleError::Io`/`Format`/`Json` naming the file, after the overview has been rendered | `render/mod.rs:156`, `output.rs:154-225` |
| | inconsistent or off-world society data | `SettleError::Format` with path `society overlay` | `guard.rs:10-15,23-50` |
| | embedded fonts fail to parse | `SettleError::Png` | `render/mod.rs:204-205,242` |
| | `--out` unwritable, PNG encode fails | `SettleError::Io`/`Png`; the file was created by `File::create` before encoding, so a partial PNG can remain; no cleanup | `render/mod.rs:291-301` |
| `tektomancer-town` | unknown site | `TownError::UnknownSite`, exit 1 | `main.rs:97`, `error.rs:28-30` |
| | planner fails a hard rule or rejects the site | `TownError::Plan`/`Site` (10) | `error.rs:9-24` |
| | bad `--window`, `--focus` with no target, window edge out of range | `TownError::Window` | `main.rs:116-118,157-158`, `block/mod.rs:198-203` |
| | library fails to load or validate; `ppsq` out of range; canvas over ceiling; layout inconsistent with library | `TownError::Tactical` | `error.rs:42-44`, `compose/mod.rs:331-342,457-469` |
| | directory create or file write fails | `TownError::Io` naming the path | `main.rs:101-112,171-176,212-217` |
| | `--json` write fails after the PNG was written | exit 1; the PNG stays | `main.rs:218,231-233` |
| | `export` fails on the second file | exit 1; `<site>-plan.json` stays | `main.rs:256-258` |
| | huge explicit `--px` | no bound; allocation failure is not handled | `render.rs:208-211` |
| `tektomancer-refine stats\|survey\|coastwet` | world fails to load, fine terrain declared but unreadable, shore layer present but unreadable (`world_source.rs:95`) | error printed as `tektomancer-refine: <e>`, exit 1 | `tektomancer-refine.rs:84-92,144-145`, `world_source.rs:77-92` |
| | malformed `--cell` | `String` error, exit 1 | `tektomancer-refine.rs:68-75` |
| | `gx · 64` overflows `i64` | unchecked multiplication (`tektomancer-refine.rs:154,181,183`); `[profile.release]` sets no `overflow-checks` (`Cargo.toml:71-72`) | |
| | a cell read or refinement fails mid-survey | survey aborts; lines for types already printed stay on stdout | `tektomancer-refine.rs:229,234,280,289` |
| `GET /v1/tactical/library` | none in the handler: `summarise` is infallible, enum serialisation failure degrades to `""` | always `200` | `world_routes.rs:371-376`, `library_dto.rs:72-77` |

- D10 retry and fallback: no retry anywhere in these entry points. The only fallback is `tektomancer-town block`'s asset substitution (§insp-town-block-render), which is recorded and printed, never an error.
- D8 concurrency: concurrent `tektomancer-settle render` processes get distinct scratch names by pid (`guard.rs:59-62`). Two CLI runs with the same `--out` race on `File::create`/`std::fs::write` with no lock; the last writer wins. `GET /v1/tactical/library` reads an immutable `Library` behind `Arc<AppState>` (`world_routes.rs:35`); concurrent requests do not interact.
- D3 input normalisation absent: `--site` is not lower-cased or trimmed (`samples.rs:22`); `--window` ignores non-numeric components (`main.rs:118`); `--focus` is case-sensitive (`main.rs:141`).

## State transitions

No persistent entity changes state. Every CLI entry point writes only the output files named in the Trigger table; none touches `society/`, the world directory or the library. The server route mutates nothing (D9 not in play).

## Invariants

1. Read-only inputs: no entry point here writes into `--world`, `society/`, or `--library` (writes only at `render/mod.rs:158-161`, `main.rs:101-112,182,218`; `tektomancer-refine` stats and survey write nothing; the route returns a body only).
2. Determinism of the drawing: `render::draw` produces identical RGB for the same society, seed and canvas (overlay pages are pinned in `crates/tektomancer-settle/tests/it/pinned.rs`). The overview export and PNG encoding are not covered by that test.
3. Determinism of town output: plans for every sample site are identical for the same seed and blocks for the same window are identical (both pinned in `crates/tektomancer-town/tests/it/pinned.rs`). Fallback resolution hashes the placement's world square, so a tag query picks the same asset in every block (`fallback.rs:7-9`). No test invokes the `tektomancer-town` binary.
4. Non-determinism by design: `tektomancer-refine stats` prints wall-clock timings (`tektomancer-refine.rs:147-158`); its counts and histogram depend only on refinement output (09 §hash). `tektomancer-refine render` (09) also prints a timing (`tektomancer-refine.rs:115-117`).
5. Library summary ordering: grounds and kits in `BTreeMap` key order, roles sorted and de-duplicated, assets sorted by id, tags sorted (`library_dto.rs:108,123,128-143`); the body is fixed for the server's lifetime because the library is loaded once (`tactical/mod.rs:196`). The reply is pinned (`crates/tektomancer-server/tests/it/table.rs`).
6. Off-world positions never reach the overlay arithmetic (`guard.rs:29-48`).
7. No test invokes the `tektomancer-settle` or `tektomancer-town` binaries; `tektomancer-refine render` is run by `crates/tektomancer-refine/tests/it/stored.rs`.

## Outcomes & side effects

| Entry point | Success stdout | Files | Exit |
|---|---|---|---|
| `tektomancer-settle render` | `wrote <out>` | RGB 8-bit PNG; scratch dir created and removed under `std::env::temp_dir()` | 0; errors `tektomancer-settle: <e>` on stderr, 1 (`main.rs:68-74`) |
| `tektomancer-town render` | summary line, `wrote <out>` | RGBA PNG | 0; errors `tektomancer-town: <e>`, 1 (`main.rs:265-268`) |
| `tektomancer-town block` | block line, fallback lines, `wrote <out>` | RGBA PNG (`raster.rs:285-297`); optional block JSON | 0 / 1 |
| `tektomancer-town info` | summary, grid line, function mix, notes | none | 0 / 1 |
| `tektomancer-town export` | `wrote <dir>` | two pretty JSON files | 0 / 1 |
| `tektomancer-refine stats` | §insp-refine-stats lines | none | 0; errors `tektomancer-refine: <e>`, 1 (`tektomancer-refine.rs:84-92`) |
| `tektomancer-refine survey` | nine type lines | none | 0 / 1 |
| `tektomancer-refine coastwet` | one pretty JSON `Report` (§insp-refine-coastwet) | none | 0 / 1 |
| `GET /v1/tactical/library` | — | none | HTTP 200, `application/json`, no `ETag` and no `Cache-Control` header (`world_routes.rs:375`; other tactical bodies carry `TACTICAL_CACHE_CONTROL`, `routes.rs:30-32`) |

- D11 termination: every CLI runs to completion or the first error; there is no cancellation handling, and an interrupted run leaves whatever output file was partly written (non-atomic writes, `render/mod.rs:291`, `main.rs:108`, `raster.rs:293`). An interrupted `tektomancer-settle render` leaves its scratch directory under the temp dir (removal only at `render/mod.rs:154`).
- D12 visibility: `tektomancer-town block` prints every library substitution; `--json` exposes the canonical (pre-fallback) block. `tektomancer-settle render` prints the world seed on the page (`text.rs:243-244`). The library summary omits ground textures' images, wall pieces' geometry and every asset that is not a prop or vegetation (`library_dto.rs:96`).
- D13 notification: none; the server writes one stderr log line per library request, with `cache=hit` and `bytes=0` fixed (`world_routes.rs:374`).
- D15 record: no record is kept beyond the output files and that log line.

## Dimensions not in play

- D1 Authority: single local actor for every CLI; the server route is unauthenticated like all v1 routes (`16-service-api.md:27`).
- D5 Money: nothing is charged, credited or balanced.
- D7 Time: no deadline, expiry or calendar; the only clock is `Instant` for printed timings (`tektomancer-refine.rs:115,147-155`, `world_routes.rs:372`), which affects no output file.
- D9 Lifecycle: no entity with states is created or changed (State transitions).
- D13 Notification: no channel exists beyond stdout, stderr and the HTTP response (Outcomes).
- D14 Effects on others: outputs are files at caller-chosen paths and an HTTP body; no shared state, cache or other actor is touched (`GET /v1/tactical/library` bypasses the render caches entirely, `world_routes.rs:371-376`).
- D15 Record and audit: nothing is persisted for later reconstruction beyond the requested output files.
