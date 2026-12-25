---
generated_at_commit: aa6fb7e88970
generated_date: 2026-11-14
capstone_version: 7.0.1
content_hash: f3fd1fc10ef2
paths_covered:
  - ":(top)crates/tektomancer-dungeon/**"
  - ":(top)crates/tektomancer-cli/src/dungeon.rs"
  - ":(top)crates/tektomancer-server/src/tactical/dungeon.rs"
  - ":(top)crates/tektomancer-server/src/tactical/dungeon_dto.rs"
  - ":(top)crates/tektomancer-server/src/tactical/mod.rs"
  - ":(top)crates/tektomancer-server/src/tactical/routes.rs"
  - ":(top)crates/tektomancer-server/src/tactical/world_routes.rs"
  - ":(top)crates/tektomancer-server/src/error.rs"
  - ":(top)crates/tektomancer-server/tests/it/**"
  - ":(top)crates/tektomancer-server/src/schema/**"
  - ":(top)crates/tektomancer-server/src/sites/**"
  - ":(top)crates/tektomancer-blocks/src/sites.rs"
  - ":(top)crates/tektomancer-blocks/tests/it/**"
absorbed_from: features/2026-11-14-dungeon-sites@2026-11-14
---

# 18 — Dungeons and caves: seeded underground battle maps and the sites that hold them

> Descriptive extraction of current behavior at commit 3ebe6f657223, not a normative design. Owns the `tektomancer dungeon` subcommand (`crates/tektomancer-cli/src/main.rs:158-160`, `crates/tektomancer-cli/src/dungeon.rs:82`), the library call `tektomancer_dungeon::generate` (`crates/tektomancer-dungeon/src/lib.rs:227`) and the routes `GET /v1/tactical/dungeon`, `/v1/tactical/dungeon.png` and `/v1/tactical/dungeon/scene` (`crates/tektomancer-server/src/tactical/routes.rs:61-63`). It also owns the sites: their placement (`crates/tektomancer-server/src/sites/place.rs`), their levels, links and traps (`crates/tektomancer-dungeon/src/site.rs`, `traps.rs`), their surface entrance (`crates/tektomancer-blocks/src/sites.rs`) and the routes `GET /v1/sites`, `/v1/sites/{id}`, `/v1/sites/{id}/levels/{n}`, `.png` and `/scene` (`crates/tektomancer-server/src/routes.rs`, `crates/tektomancer-server/src/sites/routes.rs`). The compositor that paints a level is owned by [11](11-tactical-art-compositor.md), the scene builder by [12](12-scene-data.md), the server conventions by [16](16-service-api.md).

Rule names below are descriptive labels for observed behavior; code may cite them as `// logic/18 §<rule>`.

## Trigger & preconditions

| Entry point | Inputs (defaults) | Site |
|---|---|---|
| `tektomancer dungeon` | `--seed` (1), `--kind dungeon\|cave` (dungeon), `--size WxH` (`48x36`), `--out` (`out/dungeon/layout.json`), optional `--rules`, `--meta`, `--scene`, `--render` paths, `--library` (`assets/tactical/placeholder`), `--ppsq` (128), `--grid` | `crates/tektomancer-cli/src/dungeon.rs:18-54` |
| `GET /v1/tactical/dungeon` | `seed`, or `gx` and `gy`; `kind` (`dungeon`), `w` (48), `h` (36) | `crates/tektomancer-server/src/tactical/dungeon.rs:30-74`, `:81` |
| `GET /v1/tactical/dungeon/scene` | as above | `crates/tektomancer-server/src/tactical/dungeon.rs:129` |
| `GET /v1/tactical/dungeon.png` | as above, plus `ppsq` (128) and `grid` (`0`) | `crates/tektomancer-server/src/tactical/dungeon.rs:150-150` |
| `GET /v1/sites` | optional `bbox=x0,y0,x1,y1` (whole metres), `kind` | `crates/tektomancer-server/src/sites/routes.rs:52` |
| `GET /v1/sites/{id}` | site id, a decimal string | `crates/tektomancer-server/src/sites/routes.rs:99` |
| `GET /v1/sites/{id}/levels/{n}` and `{n}.png` | level number from 1; on the PNG `ppsq` (128) and `grid` (`0`) | `crates/tektomancer-server/src/sites/routes.rs:126` |
| `GET /v1/sites/{id}/levels/{n}/scene` | as above | `crates/tektomancer-server/src/sites/routes.rs:215` |
| `tektomancer_dungeon::generate(&Params)` | `{seed, kind, width, height}` | `crates/tektomancer-dungeon/src/lib.rs:88-97`, `:229` |

- Authority: none. The CLI is a local process; the server routes carry no authentication and share the server's loopback binding and CORS (16 §api-conventions).
- Preconditions: both sides lie in `MIN_SIDE..=MAX_SIDE` = 16..=160 squares (`crates/tektomancer-dungeon/src/lib.rs:40-40`, `:106-115`). The generator reads no world data: a level is a pure function of `Params` (`crates/tektomancer-dungeon/src/lib.rs:20-21`). The server form `?gx=&gy=` requires the cell to lie inside the served world (`crates/tektomancer-server/src/tactical/world_routes.rs:92-95`). `--scene` and `--render` require a loadable library or `top:…:bottom` stack (`crates/tektomancer-cli/src/dungeon.rs:117-118`); the server uses the library it validated at startup.

## Rules

### §dgn-params

- Size parsing (CLI): `WxH` split on `x` or `X`, each side a `u32`; anything else is an error naming the text (`crates/tektomancer-cli/src/dungeon.rs:56-68`). The bounds check is `Params::check` inside `generate` (`crates/tektomancer-dungeon/src/lib.rs:228`).
- Kind: CLI `ValueEnum` `dungeon` or `cave` (`crates/tektomancer-cli/src/dungeon.rs:10-16`); server `Kind::parse`, exactly `dungeon` or `cave` (`crates/tektomancer-dungeon/src/lib.rs:64-72`).
- Server seed selection (`crates/tektomancer-server/src/tactical/dungeon.rs:44-64`): `seed` alone → that `u64`; `gx` and `gy` without `seed` → `site_seed(world_seed, gx, gy, salt)` with salt 0 for `dungeon` and 1 for `cave`; every other combination (none, `seed` with a cell, one coordinate) → `400 bad_request` "give either seed, or gx and gy (a world cell)". The server runs `Params::check` before generating (`:70-71`).
- Query keys other than `kind`, `w`, `h`, `seed`, `gx`, `gy` (and `ppsq`, `grid` on the PNG route) are ignored: `level` reads named keys only (`crates/tektomancer-server/src/tactical/dungeon.rs:34-74`).

### §dgn-site-seed

`site_seed(world_seed, gx, gy, salt) = hash2(hash_str(world_seed ^ salt, "arda-dungeon site"), gx, gy)` (`crates/tektomancer-dungeon/src/lib.rs:239-245`). A world cell therefore always opens onto the same level per kind. The `?gx=&gy=` form is unrelated to the placed sites of §site-place: it opens a level on any cell, and a site's levels take their seeds from §site-levels.

### §dgn-rng

All draws come from a SplitMix64 stream seeded `mix(seed ^ 0xD06E0B)` (`crates/tektomancer-dungeon/src/rng.rs:10-16`); built levels seed it with `seed ^ 0xB0117` (`crates/tektomancer-dungeon/src/built.rs:36`), caves with `seed ^ 0xCA7E` (`crates/tektomancer-dungeon/src/cave.rs:286`). `range(lo, hi)` is uniform in `lo..=hi` and returns `lo` when `hi <= lo` (`crates/tektomancer-dungeon/src/rng.rs:28-35`); shuffles are Fisher-Yates (`:43-48`). Cave noise uses `fbm(seed ^ 0x57A1 ^ k, …, 3 octaves)` (`crates/tektomancer-dungeon/src/cave.rs:284-284`).

### §dgn-zones

Every square belongs to a zone: `ROCK` 0, `CORRIDOR` 1, rooms, prison cells and the cavern from 2 (`crates/tektomancer-dungeon/src/grid.rs:16-21`); squares outside the map read as rock (`:57-62`). A wall stands on every unit edge between two different zones, except edges in `open` (cave mouth) and openings: rock faces are always `Run`; a floor/floor edge is an arch (no wall), a door or gate from `openings`, or a `Run` (`crates/tektomancer-dungeon/src/grid.rs:147-179`). Corridors share one zone, so crossing corridors merge without walls (`crates/tektomancer-dungeon/src/grid.rs:7-9`). Every cave wall is tagged `natural` (`crates/tektomancer-dungeon/src/cave.rs`, after the walls): the compositor draws the rock faces as smoothed outlines instead of square steps (11 §natural-walls, OI-38); the edges, the sidecar and the scene walls stay on the square grid. Built dungeon walls carry no such tag.

### §dgn-rooms

Built levels (`crates/tektomancer-dungeon/src/built.rs`):

- Binary space partition of the interior `(1, 1, w−2, h−2)` (`:261-270`). A rectangle splits along an axis only if that side is ≥ 2 × `MIN_LEAF` (7); it stops when neither axis can split, or with probability 0.2 once both sides are ≤ `MAX_ROOM` + 4 = 16. A side more than 5/4 the other is split; otherwise a coin decides. The cut position is uniform in `MIN_LEAF..=side−MIN_LEAF` (`:14-17`, `:57-97`).
- One room per leaf with both sides ≥ 5: each side uniform in `max(3, ⌊3m/5⌋)..=m` with `m = min(leaf side − 2, 12)`, offset so one rock square remains on every leaf side (`:100-113`).
- Fewer than two rooms: two fixed rooms side by side, `rw = max(⌊(w−4)/2⌋, 3)` (`:275-292`).

### §dgn-corridors

- Prim's minimum spanning tree over room centres (`centre = (x + ⌊w/2⌋, y + ⌊h/2⌋)`) by Manhattan distance, from room 0, ties to the first pair found (`crates/tektomancer-dungeon/src/built/passages.rs:25-84`, `crates/tektomancer-dungeon/src/grid.rs:53-53`).
- Loops: candidate non-tree pairs with distance ≤ `longest + ⌊longest/3⌋` (longest tree edge), sorted ascending; `loops = max(⌊n/4⌋, 1)`; the first `2 × loops` candidates are each added with probability 0.6 while fewer than `loops` loop links exist (`crates/tektomancer-dungeon/src/built/passages.rs:48-65`).
- Every link is an L-shaped 1-square path between centres, horizontal or vertical leg first by a coin; rock squares on a path become `CORRIDOR` (`:146-171`, `:325-335`).
- An opening is every path step where the zone changes; it records the rooms it enters and whether only loop paths use it (`:337-359`).

### §dgn-purposes

- Entrance: the room whose centre is nearest one of the four map corners, chosen at random; ties to the lower index (`crates/tektomancer-dungeon/src/built/rooms.rs:95-98`).
- Stairs-down room: most graph hops from the entrance over all links, then greatest centre distance, then lowest index (`:367-371`).
- Treasure: the smallest-area dead end (degree 1) that is neither entrance nor stairs-down room; with no such dead end and at least 4 rooms, the smallest other room; otherwise no treasure room (`:372-382`).
- Every other room, the stairs-down room included, takes the next purpose from a shuffled cycle of `Crypt, Barracks, Storage, Shrine, Prison, Hall` (`:383-404`).

### §dgn-openings

Per opening, in edge-key order (`crates/tektomancer-dungeon/src/built/passages.rs:151-171`):

| Condition | Result |
|---|---|
| enters the treasure room | door tagged `locked` |
| used only by loop paths, then p = 0.4 | door tagged `secret` |
| else p = 0.2 | arch (no wall) |
| else p = 0.15 | door tagged `locked` |
| else | plain door |

An arch with another opening on the adjacent edge of the same axis becomes a plain door, so no door has a free end (`:426-446`). The level description's `doors` lists every `Door` and `Gate` wall with its `locked` and `secret` tags (`:586-598`).

### §dgn-prison

A prison room of at least 4 × 5 takes a row of cells along its north rows, else its south rows, provided no opening square lies in those two rows: `⌊w/2⌋` cells 2 squares wide (the last takes the remainder) and 2 deep, each its own zone behind a `Gate` tagged `locked` on the cell's first column (`crates/tektomancer-dungeon/src/built/rooms.rs:152-208`, `:447-471`). A prison room with no free row becomes `Storage` (`:469`). Each cell gets a cot on a wall (8 tries) and a bucket (6 tries); the square outside its gate is kept clear (`:556-561`).

### §dgn-caverns

Caves (`crates/tektomancer-dungeon/src/cave.rs`):

- Seed: every interior square is floor with probability 0.54 (`FILL` = 0.46 rock); the border is rock (`:28-40`).
- Five passes of the 4-5 rule: a square becomes rock when ≥ 5 of its 3 × 3 block are rock (outside the map counts as rock), the border always rock (`:41-57`).
- Regions are labelled by orthogonal flood fill; the largest (ties to the first) is the cave. A cave under a quarter of the interior rejects the draw (`:58-77`). Up to 16 draws are made from the continuing stream; none usable is `DungeonError::Generation` "no usable cavern" (`:282-289`).
- Regions under 6 squares are filled with rock; every larger region is joined from a random square of it to the nearest already-joined square by a winding tunnel stepping in x or y by coin, carving a 3-square brush that never touches the border, at most `4 × (w + h)` steps (`:78-120`).
- The level has one room, `Cavern`, the bounding box of all floor (`:489-509`), and no doors (`:510`).

### §dgn-mouth

A random map side; among floor squares within 2 of the nearest-to-that-side floor distance and at least 2 squares from the corners, a random start (else the first floor square). A straight 2-wide tunnel runs to the side; its border edges join `open`, so they carry no wall, and the border square is the `Mouth` exit (`crates/tektomancer-dungeon/src/cave/carve.rs:117-180`, `:400-404`).

### §dgn-water

- Pools: floor squares ≥ 6 steps from the mouth, ≥ 2 from rock, with noise(scale 7) > 0.67 are 2 ft deep; above 0.73 and ≥ 3 from rock, 6 ft (`crates/tektomancer-dungeon/src/cave.rs:104-284`).
- Stream: with probability 0.8 when the cave has more than 60 floor squares, the shortest floor path between the two far ends (a double breadth-first sweep from a random floor square) gets 1 ft, or 2 ft with probability 0.3, on dry squares ≥ 3 steps from the mouth (`:311-334`).

### §dgn-ground

| Level | Square | Ground | Site |
|---|---|---|---|
| any | rock | `bedrock` (`ROCK_GROUND`), the layout's default | `crates/tektomancer-dungeon/src/lib.rs:47`, `crates/tektomancer-dungeon/src/built.rs:58`, `crates/tektomancer-dungeon/src/cave.rs:302` |
| dungeon | room | `flagstone` | `crates/tektomancer-dungeon/src/built.rs:15`, `:476-480` |
| dungeon | corridor, prison cell | `stone_floor` | `crates/tektomancer-dungeon/src/built.rs:16`, `:478-479` |
| cave | water | `gravel` | `crates/tektomancer-dungeon/src/cave.rs:146-147` |
| cave | beside water | `mud` (noise scale 3 > 0.5) or `gravel` | `crates/tektomancer-dungeon/src/cave.rs:150-153` |
| cave | ≤ 2 from rock, noise scale 6 > 0.66 | `scree`, difficult | `crates/tektomancer-dungeon/src/cave.rs:154-155` |
| cave | noise scale 5 > 0.72 | `moss` | `crates/tektomancer-dungeon/src/cave.rs:156-157` |
| cave | otherwise | `cave_floor` | `crates/tektomancer-dungeon/src/cave.rs:159` |

Every square has elevation 0 (`crates/tektomancer-dungeon/src/built.rs:131-136`, `crates/tektomancer-dungeon/src/cave.rs:308-315`). Wall kits: `stone` for dungeons, `cave` for caves (`crates/tektomancer-dungeon/src/lib.rs:42-45`, `crates/tektomancer-dungeon/src/built.rs:60`, `crates/tektomancer-dungeon/src/cave.rs:317`).

### §dgn-dress

- `Dresser::place` accepts a footprint only when every covered square is in the region and not occupied, kept or wet; a blocking item is accepted only if the region's unblocked squares stay one orthogonally connected piece (`crates/tektomancer-dungeon/src/dress.rs:128-175`, `:191-209`). Whether an item blocks is fixed per item (`blocks`, "the connectivity guard assumes the worst", `:17-19`). A placement's position is the footprint centre; rotation turns the asset's back to its wall (`:60-71`, `:175-186`).
- Kept squares (never dressed): both sides of every dungeon opening (`crates/tektomancer-dungeon/src/cave.rs:323-336`), every stair foot (`:527`, `crates/tektomancer-dungeon/src/cave.rs:191`), cave squares within 2 steps of the mouth (`crates/tektomancer-dungeon/src/cave.rs:325-329`). Water squares are never dressed (`crates/tektomancer-dungeon/src/cave.rs:324`).
- Stairs (dungeon): `prop.stairs` (up) in the entrance room, `prop.stairs_down` in the stairs-down room, 1 × 2 against a wall, sides in shuffled order with up to 12 slot draws per side; the foot square must be in the room and unused, and becomes the exit square. No slot is `DungeonError::Generation` "no wall in room … takes the …" (`crates/tektomancer-dungeon/src/built/furnish.rs:54-91`, `:622-645`).
- Descent (cave): floor squares sorted by descending mouth distance (ties by row, then column); the first whose stair back lies on rock and foot on unused floor takes `prop.stairs_down`. None is `DungeonError::Generation` "no slot for the descent" (`crates/tektomancer-dungeon/src/cave.rs:163-284`).
- Room dressing by purpose, with fixed counts and try budgets (`crates/tektomancer-dungeon/src/built/furnish.rs:191-191`); 1 torch sconce per room, 2 when the room area exceeds 30, 10 tries each (`:550-555`, `:647-660`); per corridor square a roll < 0.035 places a sconce facing an adjacent rock face, < 0.06 a rubble pile, < 0.07 bones (`:562-584`).
- Cave scatter counts from `fc` floor squares: stalagmites `fc/45 + 1` and large rocks `fc/260` on open floor (≥ 2 from rock); boulders and small rocks `fc/90`, stones `fc/120` by the wall; rubble `fc/70 + 1` anywhere dry; mushroom rings `fc/80 + 1` on moss or beside water; 1–3 bone piles; a skeleton with p = 0.5 and a treasure chest with p = 0.4 by the wall; each with 4 × count tries (`crates/tektomancer-dungeon/src/cave.rs:244-284`). Every even-indexed placed mushroom ring adds a light of radius 10 ft, colour `[120, 220, 200]`; caves have no other light (`:482-492`).

### §dgn-rules-sidecar

The sidecar has `format_version` `SIDECAR_FORMAT_VERSION` (2), the map size, one cell per square and no edge rules: rock squares `blocks_movement` and `blocks_sight`; difficult squares `difficult` (`crates/tektomancer-dungeon/src/grid.rs:181-205`, `crates/tektomancer-scene/src/sidecar.rs:32`). Only cave scree is difficult; built levels pass an all-false mask (`crates/tektomancer-dungeon/src/built.rs:88`, `crates/tektomancer-dungeon/src/cave.rs:303`, `:361`).

### §dgn-serve

- `/dungeon`: the whole `Dungeon` (`params`, `layout`, `rules`, `rooms`, `doors`, `exits`) as JSON with `Cache-Control: no-cache` and a request `ETag` (`Etags::of_request("dungeon", [], query)`, `crates/tektomancer-server/src/etag.rs:68`): a matching `If-None-Match` answers `304` before anything is generated; otherwise the level is generated on every request, with no body cache (`crates/tektomancer-server/src/tactical/dungeon.rs:112-126`, `crates/tektomancer-server/src/tactical/routes.rs:27-30`). `params.seed` is serialised as a decimal string and read from a string or a number (`#[serde(with = "tektomancer_ids::u64_str")]` on `Params::seed`, `crates/tektomancer-dungeon/src/lib.rs`), per 16 §api-conventions; the CLI's `--meta` file carries the same `params`. The body is described by the wire mirror `DungeonDto` (TS binding and JSON Schema `DungeonDto`, `crates/tektomancer-server/src/tactical/dungeon_dto.rs`), whose test round-trips dungeons and caves through it; the schema catalogue lists `/dungeon` under `DungeonDto` and `/dungeon/scene` under `SceneDto` (`crates/tektomancer-server/src/schema/mod.rs`).
- `/dungeon/scene`: `tektomancer_scene::build_scene(layout, served library, seed, Some(rules))` as JSON, where `seed = render_seed(world seed, Anchor::Name(layout name))` (`crates/tektomancer-server/src/tactical/key.rs:56`), the seed `/dungeon.png` draws with; `Cache-Control: no-cache` and a request `ETag` (`"dungeon.scene"`) with the same `304` short-circuit (`crates/tektomancer-server/src/tactical/dungeon.rs:129-147`).
- `/dungeon.png`: a request `ETag` (`"dungeon.png"`) is checked first and a match answers `304` before `ppsq` and `grid` are parsed (`crates/tektomancer-server/src/tactical/dungeon.rs:158-160`). `ppsq` in `PPSQ_OPTIONS` = {64, 96, 128}, default 128; `grid` `0`/absent or `1` (`crates/tektomancer-server/src/tactical/routes.rs:116-136`, `crates/tektomancer-server/src/tactical/mod.rs:58`). The layout passes `admit` (≤ `max_squares` = 204 × 204; render ≤ `max_render_px` = 96 Mi px; `admit_work`; `TacticalLayout::check` against the library) (`crates/tektomancer-server/src/tactical/mod.rs:326-345`, `:83-87`), is keyed by `RenderKey {world_seed, anchor = layout name, BLAKE3(layout JSON), ppsq, grid, library_version, crop: None, world_grade: false}` (`crates/tektomancer-server/src/tactical/key.rs:77-96`) (`:374-394`) and rendered or served from the PNG cache (`:400-424`). The response carries `ETag`, `Cache-Control: no-cache`, `X-Tektomancer-Cache` and `Server-Timing`, and answers `304` to a matching `If-None-Match` (`crates/tektomancer-server/src/tactical/routes.rs:179-207`).
- At the defaults a 160 × 160 level exceeds `max_render_px` at every allowed `ppsq` (160² × 64² = 104,857,600 > 100,663,296), so its PNG is refused with `413` (`crates/tektomancer-server/src/tactical/admit.rs:21-27`).
- Every request logs one line `tektomancer-server tactical <route> <detail> cache=<hit|miss> bytes=<n> <ms> ms` to stderr (`crates/tektomancer-server/src/tactical/routes.rs:147-152`).

### §dgn-cli-outputs

`tektomancer dungeon` writes, in order (`crates/tektomancer-cli/src/dungeon.rs:82-134`): the layout JSON at `--out`, then the rules sidecar at `--rules`, then `{params, rooms, doors, exits}` at `--meta`; it returns there unless `--scene` or `--render` is given. It then loads the library, writes the scene built with the level seed as render seed (`:119-122`) and renders the PNG with lighting on, the level seed and the default style (`:123-133`). Parent directories are created; each file is written with `std::fs::write`, followed by a newline (`:70-80`).

### §site-place

`Sites::place` runs inside `AppState::open`, before the listener binds, so `/v1/health` never answers ahead of the site set (`crates/tektomancer-server/src/state.rs:160`, `crates/tektomancer-server/src/main.rs:87-105`). Nothing is stored; the set is a pure function of the world, its `society/` and the serving build.

- Cell facts (`crates/tektomancer-server/src/sites/mod.rs:106`): one pass over every area reads, per cell, whether it is land, its `slope_milli_deg`, and whether it is free: land with no watercourse (`watercourse_order == 0`), no road, `built_by == 0`, and when the world has society rasters `land_use == 0`, `owner == 0` and no society road. The pass holds one `CellFacts` per world cell until the sites are chosen (about 200 MB for a 5,000 × 10,000 cell world; OI-63).
- Seats: settlements of tier village, town or city; hamlets never anchor a site (`crates/tektomancer-server/src/sites/mod.rs`, `SeatRank`).
- Dungeons (`place::choose`, `crates/tektomancer-server/src/sites/place.rs:86`): every town and city, and a village when `subseed(seed, "arda-site village", [id]) % 1000 < VILLAGE_ODDS` (100). The entrance cell is the free cell at Chebyshev distance `RING` = 2..=16 cells from the settlement's cell, inside the world's outermost ring and not already taken, with the lowest `subseed(seed, "arda-site ring", [id, x, y])`. A settlement with no such cell gets no dungeon. A city's dungeon has at least 2 levels.
- Caves: the world is cut into `TILE` = 32-cell tiles. A tile's candidate is its steepest land cell (ties to the lowest `(gy, gx)`); the entrance cell is the candidate's free orthogonal neighbour with the lowest slope (ties to the lowest `(gy, gx)`), the foot of the slope. The tile gets a cave when the candidate's slope is at least `STEEP_MILLI_DEG` (15,000), the entrance cell's slope is below `WALKABLE_MILLI_DEG` (15,000) and `subseed(seed, "arda-site cave", [tx, ty]) % 1000 < CAVE_ODDS` (300). The tile grid is fixed, so raising the odds only adds caves.
- No two sites share an entrance cell (`taken`). Without `society/` there are no seats: caves only.
- Base tier: 1 when a town or city lies within `NEAR_CELLS` = 150 cells (15 km, Euclidean) of the entrance cell, else 2.
- Site id: `subseed(kind == cave, "arda-site id", [gx, gy])` as `SiteId`, a decimal string on the wire (`crates/tektomancer-server/src/sites/place.rs:78`, `crates/tektomancer-server/src/sites/mod.rs:21`). The entrance square is the cell's centre square, `[gx × 64 + 32, gy × 64 + 32]` (`Site::entrance_gs`).
- Measured on the canonical MICRO seed-42 fixture: 21 dungeons; 47 caves at odds 400, which is why the odds are 300. Release start to `/v1/health` on that world, placement included: 2.3 s.

### §site-levels

- `level_sizes(id, min_levels)` (`crates/tektomancer-dungeon/src/site.rs:25`): `hash % 100` gives 1 level (0–39), 2 (40–79) or 3 (80–99), raised to `min_levels`; each level's size is drawn from `LEVEL_SIZES` = 32 × 24, 48 × 36, 72 × 56 at or after the previous level's index, so sizes never shrink with depth.
- `level_seed(world_seed, id, level, attempt)` (`:45`). `settle` takes the first of `MAX_ATTEMPTS` = 8 attempts whose seed is usable (`crates/tektomancer-server/src/sites/mod.rs:202`); usable means `tektomancer_dungeon::generate` succeeds and `build_scene` succeeds with the served library and the render seed of the level's name, the scene `/scene` serves (`:194`). A site with a level that fails all 8 is not placed (`build`, `:215`).
- `danger_tier(base, level) = clamp(base + level − 1, 1, 4)` (`crates/tektomancer-dungeon/src/site.rs:56`): the four character-level bands of the SRD 5.1 trap tables (1–4, 5–10, 11–16, 17–20).

### §site-links

`site::links(levels)` (`crates/tektomancer-dungeon/src/site.rs:104`) gives one `Link` per exit, in `exits` order: level 1's way up (`stairs_up` or a cave's `mouth`) leads to `Surface`; a `stairs_down` leads to the next level's way-up square; a deeper level's way up leads back to the `stairs_down` square of the level above; the deepest `stairs_down` is `Sealed`. On the wire `SiteLink` flattens this to `to` = `surface | level | sealed` with optional `level`, `to_x`, `to_y` (`crates/tektomancer-server/src/sites/dto.rs`).

### §site-traps

`traps::place(dungeon, scene, seed)` (`crates/tektomancer-dungeon/src/traps.rs:81`), called by the level handler with the level's seed and the scene `/scene` serves:

- Count: `rng.range(lo, hi)` with (1, 2) up to 768 squares, (2, 4) up to 1,728, (3, 6) above.
- A trap square has `Movement::Normal`, water depth 0, Chebyshev distance over `EXIT_CLEARANCE` = 2 from every exit, lies on neither side of a door or gate, and is used by no other trap. Traps may lie on `spawn_hints` squares.
- Kinds drawn per trap: the four pits and `poison_darts` (one trigger square); `falling_net` and `collapsing_roof` (a trigger square and the 2 × 2 `affected` block to its east, all eligible); in dungeons with an unused locked, non-secret door whose two sides are eligible, `poison_needle`, whose `squares` are those two sides and whose `door` is the edge. Caves never draw `poison_darts` or `poison_needle`.
- A net or roof that finds no 2 × 2 becomes one of the four pits on the next free square; a trap with no square at all is dropped, so a level can have fewer traps than `lo`.
- `TrapKind` lists all eleven SRD 5.1 sample traps; `fire_breathing_statue`, `rolling_sphere` and `sphere_of_annihilation` are never drawn (OI-60).
- Ids are `t1`, `t2`, … in placement order. No depth, DC or damage is carried.

### §site-image

- The level PNG is rendered from the level's layout, and on the deepest level from `site::sealed(layout)`, which swaps `prop.stairs_down` for `prop.stairs_sealed` (`crates/tektomancer-dungeon/src/site.rs:150`, `crates/tektomancer-server/src/sites/routes.rs:185`). The level body's `dungeon.layout` keeps `prop.stairs_down`.
- A door tagged `secret` is drawn as a plain run of its kit by the compositor on every tactical image (`WallSegment::drawn_role`, `crates/tektomancer-tactical/src/layout.rs:132`), and nothing paints traps; there is no reveal parameter.
- `prop.stairs_sealed` has the flags of `prop.stairs_down` (`crates/tektomancer-tactical/src/placeholders/specs.rs:235`).

### §site-entrance

- `Overlays::sites` is a fourth overlay step composed after town with `Owner::Site`, the highest owner (`crates/tektomancer-blocks/src/overlays.rs:209`); a site claim counts as made ground at any water depth (`:275`).
- `sites::layer` (`crates/tektomancer-blocks/src/sites.rs:33`) claims the squares within `CLAIM` = 3 of the entrance square, lays `flagstone` (dungeon) or `gravel` (cave) there with water depth 0 and an empty rules cell, and places `prop.site_entrance` (1 × 2) or `prop.cave_mouth` (2 × 2) ending on the entrance square's north edge. `CLEAR` = 2 is the guaranteed passable radius: the extra ring removes blocking scatter anchored beside it (footprints up to 3 × 3).
- Both props are floor-layer, height 0, non-blocking (`crates/tektomancer-tactical/src/placeholders/specs.rs:160-161`, `:234`).
- The server wraps the society overlays (or none) in `SiteOverlays` with every site's entrance (`crates/tektomancer-server/src/state.rs:140`); relief tiles keep the society overlays alone. Demo overlays (`?demo_at=`) draw no entrance.
- `library_version` stays `0.3.0+seed58`: the compositor seeds its texture picks from it (`crates/tektomancer-tactical/src/compose/mod.rs:203`), so the three props are additive under the same version.

### §site-serve

- `/sites`: `SiteList { format_version: SITE_FORMAT (1), sites }` ordered by id; `kind` filters; `bbox` keeps sites whose entrance square, compared in micrometres, lies in the box (`crates/tektomancer-server/src/sites/routes.rs:52`).
- `/sites/{id}`: `Site` (`id`, `kind`, `entrance_gs`, `cell`, `settlement_id`, `levels`: `level`, `seed`, `width`, `height`, `danger_tier`).
- `/sites/{id}/levels/{n}`: every level of the site is generated for the links; the body is `{site_id, level, danger_tier, dungeon, links, traps}` with `dungeon` serialised from the domain `Dungeon`, as `/dungeon` does (`LevelBody`, `:150`); `SiteLevel` is its wire mirror.
- `…/{n}.png` follows `/dungeon.png` (`ppsq`, `grid`, `admit`, render cache); `…/{n}/scene` follows `/dungeon/scene`.
- Every route carries `Cache-Control: no-cache` and a request `ETag`, and answers `304` to a matching `If-None-Match` before validating.
- Family `site_format` 1 in `VersionsDto` with `serde(default)`, so the frozen `WorldInfo` schema gains no required property (`crates/tektomancer-server/src/versions.rs:62`). Schemas `Site`, `SiteList`, `SiteLevel`; nine TS bindings.

## Steps

1. Parse inputs (§dgn-params); on the server, derive the seed (§dgn-site-seed) and check the size.
2. `generate`: check the size, then branch by kind (`crates/tektomancer-dungeon/src/lib.rs:227-233`).
3. Dungeon: rooms (§dgn-rooms) → zone grid → spanning tree, loops and corridors (§dgn-corridors) → purposes (§dgn-purposes) → openings (§dgn-openings) → prison cells (§dgn-prison) → squares (§dgn-ground) → walls (§dgn-zones) → stairs, room, cell and corridor dressing (§dgn-dress) → door list, room list, sidecar (§dgn-rules-sidecar) (`crates/tektomancer-dungeon/src/built.rs:35-96`).
4. Cave: caverns (§dgn-caverns) → mouth (§dgn-mouth) → water (§dgn-water) → ground (§dgn-ground) → walls with the mouth open → descent and scatter (§dgn-dress) → lights → cavern room, sidecar (`crates/tektomancer-dungeon/src/cave.rs:284-358`).
5. Emit: CLI files (§dgn-cli-outputs) or the route's body (§dgn-serve).

## Branches

- Kind: `Dungeon` → `built::generate`; `Cave` → `cave::generate` (`crates/tektomancer-dungeon/src/lib.rs:229-232`).
- Seed source on the server: explicit `seed` or world cell (§dgn-params).
- Fewer than two BSP rooms → the two-room fallback (`crates/tektomancer-dungeon/src/built/rooms.rs:76-93`).
- No dead end and fewer than 4 rooms → no treasure room, so no forced `locked` door (`crates/tektomancer-dungeon/src/built/rooms.rs:109-119`).
- Prison without a free row → `Storage` (`crates/tektomancer-dungeon/src/built.rs:107`).
- Cave draw too small → redraw, up to 16 (`crates/tektomancer-dungeon/src/cave.rs:288-293`); no stream when the stream roll fails or the cave has ≤ 60 floor squares (`:311`).
- CLI without `--scene`/`--render` → no library load (`crates/tektomancer-cli/src/dungeon.rs:114-116`).

## Unhappy paths

| Failure | CLI | Server | Site |
|---|---|---|---|
| malformed size | error "size `…` is not WxH" or a number error, nonzero exit | `w`/`h` not a `u32` → `400 bad_request` | `crates/tektomancer-cli/src/dungeon.rs:56-68`, `crates/tektomancer-server/src/tactical/dungeon.rs:34-34` |
| side outside 16..=160 | `DungeonError::Params`, nonzero exit | `400 bad_request` | `crates/tektomancer-dungeon/src/lib.rs:104-113`, `crates/tektomancer-server/src/tactical/dungeon.rs:71-72` |
| unknown kind | clap rejects | `400 bad_request` | `crates/tektomancer-cli/src/dungeon.rs:24-25`, `crates/tektomancer-server/src/tactical/dungeon.rs:38-41` |
| no seed / seed and cell / one coordinate | n/a (seed defaults to 1) | `400 bad_request` | `crates/tektomancer-server/src/tactical/dungeon.rs:59-63` |
| cell outside the world | n/a | `400 out_of_range` | `crates/tektomancer-server/src/tactical/world_routes.rs:92-95`, `crates/tektomancer-server/src/error.rs:124-126` |
| bad `ppsq` or `grid` | n/a (`--ppsq` any `u32`) | `400 bad_request` | `crates/tektomancer-server/src/tactical/routes.rs:116-136` |
| generator cannot meet its own invariants (no cavern in 16 draws, no stair slot, no descent slot) | `DungeonError::Generation`, nonzero exit | `500 internal` | `crates/tektomancer-dungeon/src/cave.rs:289-290`, `:432-434`, `crates/tektomancer-dungeon/src/built/furnish.rs:67-72`, `crates/tektomancer-server/src/tactical/dungeon.rs:76-79` |
| unknown site id, or not a decimal number | n/a | `404 not_found` | `crates/tektomancer-server/src/sites/routes.rs:24` |
| level 0 or past the last level | n/a | `404 not_found` | `crates/tektomancer-server/src/sites/routes.rs:140`, `:33` |
| level not a number | n/a | `400 bad_request` | `crates/tektomancer-server/src/sites/routes.rs:140` |
| bad `bbox` or `kind` on `/sites` | n/a | `400 bad_request` | `crates/tektomancer-server/src/sites/routes.rs:52` |
| `bbox` with no site, or a world with none | n/a | `200`, empty list | `crates/tektomancer-server/src/sites/routes.rs:52` |
| a site level's seed fails 8 attempts at placement | n/a | the site is not placed | `crates/tektomancer-server/src/sites/mod.rs:202`, `:215` |
| an area cannot be read at placement | n/a | the server refuses to start | `crates/tektomancer-server/src/sites/mod.rs:106` |
| render too large / layout invalid for the library | render error, nonzero exit | `413 payload_too_large` / `422 invalid_layout` | `crates/tektomancer-server/src/tactical/mod.rs:326-345` |
| scene build failure | error, nonzero exit | `500 internal` "scene: …" | `crates/tektomancer-cli/src/dungeon.rs:120`, `crates/tektomancer-server/src/tactical/dungeon.rs:85-129` |
| library unreadable | error "loading …", nonzero exit | server refuses to start (16) | `crates/tektomancer-cli/src/dungeon.rs:117-118` |
| write failure midway | earlier files stay written; no rollback, no temp-file rename | n/a | `crates/tektomancer-cli/src/dungeon.rs:77-80`, `:94-133` |

- Retry: not implemented beyond the 16 cavern draws; a `Generation` error is final for that seed and size (`crates/tektomancer-dungeon/src/cave.rs:288`).
- Concurrency: generation is pure and holds no state; concurrent server requests for the same level each regenerate it (`crates/tektomancer-server/src/tactical/dungeon.rs:76-79`); only the PNG goes through the render cache (§dgn-serve).
- Repetition: running the CLI twice overwrites the same files (`std::fs::write`, `crates/tektomancer-cli/src/dungeon.rs:79`).
- Generation success is asserted by the tests for 66 levels only (2 kinds × sizes 16×16, 32×24, 48×36, 72×56 × 8 seeds and one of 160×160, `crates/tektomancer-dungeon/tests/it/main.rs`); other seeds and sizes have no tested guarantee against `Generation` errors.

## State transitions

None in the generator: no entity has a lifecycle and nothing is stored (`crates/tektomancer-dungeon/src/lib.rs:20-21`). The CLI goes from nothing to files on disk, layout first (§dgn-cli-outputs). The site set is built once in `AppState::open` and never changes while the process lives. The server's only state change after that is a PNG cache insertion keyed by `RenderKey` (`crates/tektomancer-server/src/tactical/images.rs:27`).

## Invariants

Asserted by `crates/tektomancer-dungeon/tests/it/main.rs` over its 66-level sweep:

1. Determinism: the same `Params` give the same level. Levels and renders are pinned as digests (`crates/tektomancer-dungeon/tests/golden/`), and server replies in `crates/tektomancer-server/tests/golden/`.
2. Every layout passes `TacticalLayout::check` against the placeholder library and builds a scene.
3. Reachability: from the first exit, every non-impassable square is reachable with all doors, gates and secret doors opened.
4. No floating door: every door or gate lies between two floor squares and both its ends touch another wall segment (`tests/it/check.rs`).
5. Exits: every level has `StairsDown`; dungeons `StairsUp`; caves a `Mouth`; every exit square is floor.
6. Scene rules: rock squares are impassable and heavily obscured; every wall blocks movement and every opening starts closed.
7. Cave walls are all tagged `natural`, assemble into no kit pieces and draw as smoothed outlines; built dungeon walls are never `natural`.
8. Out-of-range sizes are refused; the server's replies to bad queries are pinned (`crates/tektomancer-server/tests/it/table.rs`).
9. Every placed id exists in the committed placeholder library (`crates/tektomancer-dungeon/README.md` "Vocabulary"; enforced by invariant 2).

Sites, asserted on the MICRO seed-42 worlds (`crates/tektomancer-server/tests/it/rules.rs`) and by the crate tests named:

- The listing is pinned (`crates/tektomancer-server/tests/it/table.rs`).
- Level tiers rise by exactly 1 and a `settlement_id` is only on dungeons; level counts and sizes are pinned (`crates/tektomancer-dungeon/tests/it/main.rs`).
- A level's inner `dungeon` equals `/v1/tactical/dungeon` for the level's seed, kind and size; exactly one link per site is `sealed` and level 1 has one `surface` link. Links are symmetric (`crates/tektomancer-dungeon/tests/it/main.rs`).
- The level image equals `/dungeon.png` on every level but the deepest; a `secret` door renders as a run (`crates/tektomancer-dungeon/tests/it/main.rs`).
- Traps satisfy §site-traps and all eight placed kinds occur (`crates/tektomancer-dungeon/tests/it/main.rs`).
- A cave entrance is drawn, its 5 × 5 is passable and dry, and the block border is reachable from it; a window without an entrance is unchanged (`crates/tektomancer-blocks/tests/it/windows.rs`).
- Without `society/`: caves only, base tier 2.
- Attempts run in order, the first usable seed wins, eight failures give the level up (`crates/tektomancer-server/src/sites/mod.rs`, tests).
- No test covers `413` on the level PNG or a placement read failure.

## Outcomes & side effects

- CLI success: one summary line `<name>: WxH squares, N rooms, N doors, N props -> <out>`, plus `rendered <png> (WxH px)` with `--render`; files as §dgn-cli-outputs; exit 0 (`crates/tektomancer-cli/src/dungeon.rs:95-104`, `:132`). Layout names are `dungeon_<seed>` or `cave_<seed>` (`crates/tektomancer-dungeon/src/built.rs:58`, `crates/tektomancer-dungeon/src/cave.rs:302`).
- Server success: JSON or PNG bodies per §dgn-serve and one stderr log line per request.
- Failure: CLI prints the anyhow chain and exits nonzero; the server answers `{"error": {code, status, message}}` (16 §api-errors).
- Render seed differs by entry point: the CLI renders and builds scenes with the level seed (`crates/tektomancer-cli/src/dungeon.rs:120`, `:129`); the server draws the PNG and builds the scene with `render_seed(world seed, Anchor::Name(layout name))` (`crates/tektomancer-server/src/tactical/key.rs:56`, `crates/tektomancer-server/src/tactical/dungeon.rs:138-145`, `:166`), so the same level can paint differently in texture variants between CLI and server, while the server's scene and image agree (`crates/tektomancer-server/tests/it/rules.rs`).
- Records: nothing is persisted by the server; the CLI files are the only record and carry their `params` in `--meta` (`crates/tektomancer-cli/src/dungeon.rs:108-113`).

## Dimensions not in play

- D1 Authority: one local actor (CLI) or an unauthenticated loopback client (server); no roles (`crates/tektomancer-server/src/main.rs:27-29`).
- D5 Money: nothing is charged or credited.
- D7 Time: no deadlines, expiry or clock input; generation reads no clock (`crates/tektomancer-dungeon/src/lib.rs:20-21`). The server's `Instant` timing affects only the log line and `Server-Timing` (`crates/tektomancer-server/src/tactical/dungeon.rs:117-124`).
- D9 Lifecycle: no entity changes state (State transitions).
- D11 Termination: a single synchronous step per call; an abandoned CLI run leaves whichever files were already written (Unhappy paths).
- D12 Visibility: the level bodies return everything, secret doors and traps included and marked; nothing is hidden from the caller. Images hide what a player must not see: a `secret` door is drawn as a plain run and no trap is painted (§site-image). Which secrets a party has found is the consumer's state.
- D13 Notification: nobody is notified; stdout/stderr only.
- D14 Effects on others: generation touches no world, society or other client state; the PNG cache is shared and bounded (16 §api-cache).
- D15 Record and audit: no journal; reproducibility comes from `params` (seed, kind, size) alone.
