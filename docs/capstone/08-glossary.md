---
generated_at_commit: b6cae7350f6b
generated_date: 2026-10-13
capstone_version: 7.0.1
content_hash: 290ecb60fc76
paths_covered:
  - ":(top)crates/*/src/**"
  - ":(top)tests/**"
---

# Glossary

## Concepts

Terms are grouped by layer. Each row gives the meaning in this system and its definition site. Hydrology terms are the subset still needed to read the stored-world types; the full water model is in `02-models.md` and `logic/01`–`02` (not repeated here).

### Scales and frames

| Term | Meaning in Tektomancer | Definition site |
|---|---|---|
| Continent | The coarse 1 km world grid produced by plates, tectonics and upsampling before any area exists; one `Tier` of the core RNG key. | `crates/tektomancer-gen/src/continent/mod.rs:143`, `crates/tektomancer-core/src/rng.rs:19` |
| Area (area tile) | A 512 × 512-cell tile, 51.2 km on a side; the unit of storage and of the legacy generation stages. Directory name `<ax>_<ay>`. | `crates/tektomancer-core/src/coords.rs:7`, `crates/tektomancer-core/src/coords.rs:15` |
| Cell | One 100 m square of an area; the `Cell` record holds height, terrain, cover, climate, drainage, road, `built_by` and the rest of the stored per-cell facts. | `crates/tektomancer-core/src/coords.rs:9`, `crates/tektomancer-core/src/cell.rs:66` |
| `CellKey` | A global (whole-world) signed cell coordinate used by the tactical crates; neighbourhoods may step past the world edge and sources clamp. | `crates/tektomancer-refine/src/source.rs:16` |
| Fine terrain / fine lattice | The canonical height field at 39.0625 m spacing, stored at `terrain/fine.bin`; every consumer samples it. Lattice node (0,0) sits at the centre of cell (0,0) (`FINE_FRAME_OFFSET_UM` = 50 m). | `crates/tektomancer-gen/src/formation/mod.rs:76`, `crates/tektomancer-core/src/formats/manifest.rs:43`, `crates/tektomancer-core/src/terrain.rs:30` |
| Legacy vs fine terrain | CLI `--terrain` choice: `legacy` (default) runs the original continent/area stages; `fine` forms the fine lattice with a recipe. | `crates/tektomancer-cli/src/main.rs:51`, `crates/tektomancer-cli/src/main.rs:193` |
| Recipe | A versioned fine-formation rule set (`V5`–`V8`); the number is the manifest's `recipe_version`. New worlds use 7, the newest is 8. | `crates/tektomancer-gen/src/formation/mod.rs:201`, `crates/tektomancer-core/src/formats/manifest.rs:58`, `crates/tektomancer-core/src/formats/manifest.rs:63` |
| MICRO | The small fixed generation config (102 × 204 km, latitude 35–55°) used by tests and examples; "MICRO 42" is that config with seed 42. | `crates/tektomancer-core/src/config.rs:63` |
| Square (tactical) | One 5-ft square of the tactical layer: a 100 m cell is 64 × 64 squares, so a square is exactly 1.5625 m (a binary fraction, exact in floating point). | `crates/tektomancer-refine/src/context.rs:32`, `crates/tektomancer-blocks/src/pipeline.rs:15`, `crates/tektomancer-ways/src/input.rs:12` |
| Square size constant | `SQUARE_SIZE_UM`, 1,562,500 µm: 64 squares (`BLOCK_SQUARES`) make exactly one 100 m cell. Play calls a square five feet (1.524 m), a deliberate 2.5 % horizontal compression (logic/09 §square-frame); the five-foot `SQUARE_SIZE_MM` was deleted (review 3.4-11). | `crates/tektomancer-core/src/coords.rs` |
| Block (refined) | One cell refined to 64 × 64 squares by `tektomancer-refine`; the unit `tektomancer-blocks` caches. | `crates/tektomancer-refine/src/block.rs:36` |
| Window | A rectangle of global squares that a tactical crate renders at once; `tektomancer-blocks` caps it at 256 squares a side. | `crates/tektomancer-blocks/src/pipeline.rs:17`, `crates/tektomancer-town/src/block/mod.rs:48`, `crates/tektomancer-ways/src/plan/mod.rs:27` |
| Tactical | The 5-ft battle-map layer: `TacticalLayout` plus its art library and rules data. "Tactical zoom" is the client view of these maps. | `crates/tektomancer-tactical/src/lib.rs:1` |
| Refine | Turning one world cell into a natural tactical block: contoured elevation, rivers and shores, border corners, WFC ground, Poisson scatter and a rules sidecar, from the seed and global coordinates only. | `crates/tektomancer-refine/src/lib.rs:1`, `crates/tektomancer-refine/src/lib.rs:68` |
| Midzoom | On-demand ~10 m relief between the stored 39 m field and the tactical layer, grown only for tiles on screen; keeps every 39 m cell mean and every saved river and lake. | `crates/tektomancer-midzoom/src/lib.rs:1`, `crates/tektomancer-midzoom/src/lib.rs:61` |
| Origin | A layout's world position of square (0,0), in world squares; the compositor hashes and samples noise at world coordinates so adjacent blocks join. | `crates/tektomancer-tactical/src/layout.rs:37` |

### World generation and storage

| Term | Meaning in Tektomancer | Definition site |
|---|---|---|
| World | A saved directory: manifest, continent layers, shared hydrology, area layers and terrain layers. A pre-1.0 `blocks/` folder is ignored. The facade's `World` loads the manifest first and fills per-area caches lazily. | `crates/tektomancer/src/world.rs:19`, `crates/tektomancer-core/src/formats/manifest.rs:67` |
| `format_version` | The stored-world major, currently 4; loaders refuse any other major. Separate versions exist per document (water layer, render JSON schema, sidecars, scene, server contract). | `crates/tektomancer-core/src/formats/mod.rs:24`, `crates/tektomancer-core/src/formats/water.rs:32`, `crates/tektomancer-render/src/json.rs:14` |
| `SeedKey` / subseed | The core stream key `(tier, stage, x, y, attempt)`; BLAKE3 over seed and key gives a ChaCha8 key. `tektomancer_ids::subseed` is the product layers' named sub-generator seed. | `crates/tektomancer-core/src/rng.rs:50`, `crates/tektomancer-core/src/rng.rs:78`, `crates/tektomancer-ids/src/hash.rs:138` |
| Stable hash | `tektomancer_ids::hash(seed, tag, args)`: the SplitMix64 chain every tactical rule uses for picks that two crates or two blocks must agree on; `tag` is FNV-1a of the rule name. | `crates/tektomancer-ids/src/hash.rs:66`, `crates/tektomancer-ids/src/hash.rs:108` |
| `TileId` | A u16 index into a tile vocabulary, not a coordinate. `tektomancer-refine` has its own corner-tile vocabulary (the 24-tile block vocabulary was retired in 1.0). | `crates/tektomancer-refine/src/tiles.rs:20` |
| `PreparedTerrain` | Canonical heights, rainfall and temperature arrays that shared water consumes before final area composition. | `crates/tektomancer-gen/src/hydrology/types.rs:31` |
| Shared evolution | The whole-domain fine erosion that runs 160 iterations before areas are composed. | `crates/tektomancer-gen/src/area/evolution.rs:21` |
| Resource admission | RAM, scratch, work and I/O capacity checks made before generation writes; exceeding a limit is a typed error, never a different result. | `crates/tektomancer-gen/src/hydrology/types.rs:76` |
| Wetness | Saved 0–255 standing-water tendency per cell; distinct from soil `moisture` and from `forest_density` (canopy closure). | `crates/tektomancer-core/src/cell.rs:96`, `crates/tektomancer-core/src/cell.rs:82`, `crates/tektomancer-core/src/cell.rs:84` |
| HAND | Height above the nearest downstream channel, stored per cell in decimetres. | `crates/tektomancer-core/src/cell.rs:94` |
| `built_by` | The settlement that built on a cell; 0 when none. Contract 3 serves it as a settlement id string. | `crates/tektomancer-core/src/cell.rs:100` |
| Golden world | The MICRO fixture whose per-file fingerprints are compared by `tests/golden_world.rs`; `TEKTOMANCER_BLESS=1` rewrites them. | `tests/golden_world.rs:71`, `tests/golden_world.rs:84` |

### Water

| Term | Meaning in Tektomancer | Definition site |
|---|---|---|
| `Litres` / `DischargeMilli` | Exact u128 annual volume, and u64 whole litres per second (thousandths of m³/s). | `crates/tektomancer-core/src/hydrology.rs:105`, `crates/tektomancer-core/src/fixed.rs:83` |
| P / A / E / R / D cell budget | Per 100 m cell: precipitation, actual land loss, open-water evaporation, runoff and added wet-support cost, computed from rainfall and monthly evaporation. | `crates/tektomancer-gen/src/hydrology/annual_aggregation.rs:40`, `crates/tektomancer-gen/src/hydrology/annual_aggregation.rs:55` |
| `GlobalLake` | One connected representative lake with whole-mm surface; local fragments share its identity and level. | `crates/tektomancer-core/src/hydrology.rs:197` |
| `GlobalReach` / `RiverSegment` | A reach owns annual flow and downstream identity; a segment is its tile-local fragment carrying `global_reach_id`. | `crates/tektomancer-core/src/hydrology.rs:235`, `crates/tektomancer-core/src/objects.rs:36` |
| `ReachId` / point reach | Directed reach identity; bit 63 tags a point reach for a terminal with no directed step. | `crates/tektomancer-core/src/hydrology.rs:24`, `crates/tektomancer-core/src/hydrology.rs:78` |
| `JunctionId` | A dry junction named by its packed global (y,x); no separate junction table. | `crates/tektomancer-core/src/hydrology.rs:28` |
| `BasinId` | Stable identity of a coalesced physical basin, independent of whether its lake is wet, dry or spilling. | `crates/tektomancer-core/src/hydrology.rs:20` |
| Spill connection | The actual adjacent source/target cells and sill of a basin's exit. | `crates/tektomancer-core/src/hydrology.rs:164` |
| `AnnualCatchment` | Terminal ownership and contributing cells of a catchment. | `crates/tektomancer-core/src/hydrology.rs:216` |
| `SharedCrossing` | A directed water transfer across an area boundary, copied into both areas. Unrelated to road crossings. | `crates/tektomancer-core/src/hydrology.rs:257` |
| Area hydrology context | Bounded copies of global water records an area needs to interpret and rasterize itself, including neighbours touching it. | `crates/tektomancer-core/src/hydrology.rs:296` |
| Channel width | One integer helper maps discharge to physical width in decimetres. | `crates/tektomancer-core/src/hydrology.rs:118` |

### Tactical maps and art

| Term | Meaning in Tektomancer | Definition site |
|---|---|---|
| `TacticalLayout` | A W × H battle map: row-major squares (ground key, elevation in feet), edge walls, placements, lights and an optional origin. The shared output of refine, fields, ways, town and dungeon. | `crates/tektomancer-tactical/src/layout.rs:15`, `crates/tektomancer-tactical/src/layout.rs:43` |
| Catalogue / asset / library | The art manifest (`Catalog`) lists assets by class and layer; a `Library` is a catalogue plus its images. | `crates/tektomancer-tactical/src/catalog.rs:15`, `crates/tektomancer-tactical/src/catalog.rs:70`, `crates/tektomancer-tactical/src/library.rs:18` |
| Placeholder library | The code-generated library at 128 px per square that every imported library falls back to. | `crates/tektomancer-tactical/src/placeholders/mod.rs:28`, `crates/tektomancer-tactical/src/placeholders/mod.rs:217` |
| Library stack | `top:…:bottom` list of libraries, leftmost wins; fallback is resolved per thing the compositor picks among, so styles never mix inside one pick. | `crates/tektomancer-tactical/src/library_stack.rs:5` |
| Take (`.altN`) | A variant of one asset, id suffixed `.alt<N>`; a placement draws one take hashed from seed and world position, and an explicit take id pins it. | `crates/tektomancer-tactical/src/library.rs:270`, `crates/tektomancer-tactical/src/layout.rs:141` |
| ppsq | Pixels per square. Clients may request 64, 96 or 128 (default 128); the importer and placeholders use 128. | `crates/tektomancer-server/src/tactical/mod.rs:57`, `crates/tektomancer-art-import/src/lib.rs:59` |
| Wall kit | A named family of wall pieces (`stone`, `timber`, `wattle`, …) a `WallSegment` draws with; run, door, window or gate by `WallRole`. | `crates/tektomancer-tactical/src/layout.rs:80`, `crates/tektomancer-tactical/src/catalog.rs:367` |
| Partition | Edge tag for an interior wall inside one building; drawn with `<kit>_partition` art or the kit squeezed to 50 % thickness. Blocks like any wall. | `crates/tektomancer-tactical/src/layout.rs:109`, `crates/tektomancer-tactical/src/compose/sprites.rs:35` |
| Party wall | Edge tag for an outer wall two buildings share; drawn as an exterior wall. `tektomancer-town` classifies every building edge as `Shell`, `Partition` or `Party`. | `crates/tektomancer-tactical/src/layout.rs:112`, `crates/tektomancer-town/src/block/walls.rs:20` |
| World tint | Optional grade that pulls ground and water layers toward the world map's colour at their location before sprites are drawn, from a world-anchored lattice so shared pixels tint identically. | `crates/tektomancer-tactical/src/compose/world_tint.rs:45` |
| WFC | Generic wave-function collapse over a grid of `TileSet` bitsets with adjacency rules, up to 8 attempts; a dependency of `tektomancer-refine` and `tektomancer-town` (`tektomancer-refine` also keeps its own corner-tile `Problem` in `src/wfc.rs`). | `crates/tektomancer-wfc/src/solve.rs:51`, `crates/tektomancer-wfc/src/set.rs:10`, `crates/tektomancer-wfc/src/solve.rs:23` |
| Overlays | The seam by which ways, fields and town layers are composed onto a refined window, in that order. `SocietyOverlays` reads world society data. | `crates/tektomancer-blocks/src/overlays.rs:114`, `crates/tektomancer-blocks/src/society/mod.rs:91` |
| Reservation / `Owner` | Who claims a square, in rising precedence natural < verge < fields < croft < water < ways < town; verge and croft are soft claims of ways and town. | `crates/tektomancer-blocks/src/overlays.rs:26` |
| Made ground | Town footprint over at most 1 ft of standing water (quays, filled shore or marsh fringe); the town outranks water there. | `crates/tektomancer-blocks/src/overlays/compose.rs:11` |
| Composed block | One `TacticalLayout` with world origin plus one rules sidecar, built from the same layout so image and rules agree. | `crates/tektomancer-blocks/src/pipeline.rs:21` |
| Rules sidecar | Per-square SRD rules beside a layout (format 2) plus edge rules for parapets, retaining walls, hedges and field walls; merged into the scene. | `crates/tektomancer-scene/src/sidecar.rs:32`, `crates/tektomancer-scene/src/sidecar.rs:37` |
| Scene | Game-facing data for a layout: per-square movement, climb mask, cover, obscurement, elevation, walls with door state, lights, regions and spawn hints. Identity is seed plus library version. | `crates/tektomancer-scene/src/types.rs:247`, `crates/tektomancer-scene/src/types.rs:35`, `crates/tektomancer-ids/src/cover.rs:13` |
| Token | An NPC placed on a tactical block: npc id, square, building, settlement and kind `worker` or `resident`. | `crates/tektomancer-server/src/tactical/tokens.rs:26` |
| Dungeon | An underground battle map: `Kind::Dungeon` (BSP rooms, MST corridors with loops, locked and secret doors) or `Kind::Cave` (cellular-automaton caverns); an ordinary layout plus sidecar. | `crates/tektomancer-dungeon/src/lib.rs:197`, `crates/tektomancer-dungeon/src/lib.rs:52`, `crates/tektomancer-dungeon/src/lib.rs:227` |
| Ways | Roads and crossings drawn at 5-ft scale onto a window: surfaces, verges, ditches, benches, switchbacks, bridges, fords, ferries, toll houses. | `crates/tektomancer-ways/src/lib.rs:1`, `crates/tektomancer-ways/src/lib.rs:103` |
| Fields | Countryside land use at 5-ft scale: strips, enclosed fields, pasture, meadows, orchards, woodland, farmsteads, mills, mines. | `crates/tektomancer-fields/src/lib.rs:1`, `crates/tektomancer-fields/src/window.rs:59` |
| Export overlay (`BandOverlay`) | The hook that paints on finished RGB row groups just before the overview or area exporter encodes them; `None` is exactly the no-overlay path. The society layer supplies it from above the renderer. | `crates/tektomancer-render/src/overlay.rs:18` |
| Works | The worked land of a pixel window apart from relief (parcels, coarse land-use tone, roads, settlement plans), shared by relief tiles (`LandWindow`) and area exports (`AreaLandOverlay`). | `crates/tektomancer-midzoom/src/land/mod.rs:137`, `crates/tektomancer-midzoom/src/land/export.rs:30` |
| Bake | `POST /v1/tactical/bake`: a background, uncached, content-addressed job that renders a client-edited cell into the WebP tile set the client stores; finished sets wait in a byte budget until deleted. | `crates/tektomancer-server/src/tactical/bake.rs:1`, `crates/tektomancer-server/src/tactical/bake_dto.rs:126` |
| Splice (apron) | Pasting the posted cell layout over the centre of the cell's apron block so its edges join unedited neighbours; items go by anchor and appear once. | `crates/tektomancer-server/src/tactical/splice.rs:76` |

### Settlements and towns

| Term | Meaning in Tektomancer | Definition site |
|---|---|---|
| Settlement | One placed settlement in `society/settlements.json`: id, name, tier, population, functions, wealth, culture and more. | `crates/tektomancer-settle/src/model.rs:17` |
| Settlement tier | `Hamlet` (12–80 people), `Village` (a few hundred), `Town` (1,000–8,000), `City` (8,000+). `tektomancer-ids` owns the enum; every crate uses it. | `crates/tektomancer-ids/src/settlement.rs` |
| Realm | A polity of settlements in `society/realms.json`, with a generated name and English gloss. | `crates/tektomancer-settle/src/realms.rs:39` |
| Political map | The default look of `tektomancer-settle render` and the `political` overlay of overviews and overview tiles: each realm's own colour (one per realm, never shared) as an inner edge band at its borders, dark dash-dot borders over a pale halo, ivory cased roads, no area fill (logic/16 §political-map). | `crates/tektomancer-settle/src/render/political.rs`, `crates/tektomancer-settle/src/render/palette.rs` |
| World scale | An image coarser than 30 m per pixel (`render::scale::HAMLET_MAX_M`): the offline page, overview exports and overview tiles. It shows cities, towns and villages; hamlets and the tracks built to them are area-scale only (logic/04 §overlay). | `crates/tektomancer-settle/src/render/scale.rs` |
| Crossing / pass | A road crossing water (bridge, ford or ferry) or a mountain pass, as world objects in metres. | `crates/tektomancer-settle/src/crossings.rs:22`, `crates/tektomancer-settle/src/crossings.rs:46` |
| `RoadClass` | Canonical road codes `none`, `track`, `road`, `highway`, `footpath`. | `crates/tektomancer-ids/src/road.rs:14` |
| `LandUse` | Canonical 100 m land-use classes (`built`, `field`, `pasture`, `orchard`, `woodland`, `mill`, `mine`, `meadow`, `fallow`, `farmstead`, …). | `crates/tektomancer-ids/src/land_use.rs:16` |
| `Biome` / culture | Closed settlement biome list shared through `tektomancer-ids`; culture keys come from `tektomancer-npc` content data and `tektomancer-settle`'s `Culture`. | `crates/tektomancer-ids/src/biome.rs:15`, `crates/tektomancer-settle/src/culture.rs:18` |
| `BuildingFunction` / craft | Snake-case building function keys (32); a workshop's craft travels beside it as `craft:<key>`. | `crates/tektomancer-ids/src/function.rs:16`, `crates/tektomancer-ids/src/function.rs:201` |
| `TownSite` | The settlement record a town plan is drawn from. | `crates/tektomancer-town/src/site.rs:28` |
| `TownPlan` | A complete town: streets, bridges, square, plots, districts, wall, castle, buildings, `fabric`, plus non-serialized grid and per-building looks. | `crates/tektomancer-town/src/plan/types.rs:310` |
| Plot | A burgage or toft along a street frontage, with frontage, depth, district and inside-wall flag. | `crates/tektomancer-town/src/plan/types.rs:130` |
| District | Functional quarter of a town: market, residential, craft, waterfront, religious, castle, suburb, farmstead. | `crates/tektomancer-town/src/plan/types.rs:108` |
| Croft | Open ground inside the built-up footprint (paddock, orchard, kitchen garden, small green, work yard). In block composition it is a soft town claim that yields to water and roads. | `crates/tektomancer-town/src/plan/grid.rs:57`, `crates/tektomancer-blocks/src/overlays.rs:33` |
| Ambitus | A one-square eaves-drip gap kept in the last column of some street-front row plots: 25 % in towns, 15 % in cities, none in villages, never on the market square or under a three-square frontage. | `crates/tektomancer-town/src/plan/params.rs:29`, `crates/tektomancer-town/src/plan/place.rs:103` |
| Fabric | The settlement facts behind building materials: wealth, merchant, biome, forest and stone at hand, great fires and golden age from history. Layout-neutral. | `crates/tektomancer-town/src/plan/types.rs:374` |
| Look | One building's shell kit, partition kit and floor, drawn from the fabric table. | `crates/tektomancer-town/src/block/kits.rs:292`, `crates/tektomancer-town/src/block/kits.rs:337` |
| Kit chain | Fallback order from a kit a library lacks to one it has (e.g. `log` → timber, `adobe` → stone). | `crates/tektomancer-town/src/block/fallback.rs:66` |
| Gazetteer feature | A named natural feature of the world map (`sea`, `bay`, `lake`, `island`, `cape`, `forest`, `marsh`, `mountain` range or `river`) with anchor, optional label path, extent, rank 1 to 5 and first zoom; stored in `society/gazetteer.json` and served with settlement points as `Gazetteer` (distinct from the text `Gazetteer` of the society crate). | `crates/tektomancer-settle/src/gazetteer/mod.rs:136`, `crates/tektomancer-settle/src/gazetteer/list.rs:88`, `crates/tektomancer-server/src/schema/mod.rs:147` |
| Range (mountain range) | Summits within `link_m` of each other whose ridge never drops more than `SADDLE_MM` below the lower summit, at least `min_peaks` of them; one `mountain` gazetteer feature. | `crates/tektomancer-settle/src/gazetteer/range.rs:1`, `crates/tektomancer-settle/src/gazetteer/mod.rs:67` |
| Tile labels | Gazetteer feature names (spread along the feature, italic on water) and settlement names placed once per zoom level, greedy by rank, then clipped to the window so neighbouring tiles agree. | `crates/tektomancer-settle/src/render/tilelabels.rs:1` |

### People and society

| Term | Meaning in Tektomancer | Definition site |
|---|---|---|
| NPC / `NpcId` | An inhabitant with name, ancestry, age, home, job, personality, relationships and an SRD 5.1 sheet. Its id is `subseed(settlement, "npc-id", [building, index])`. | `crates/tektomancer-npc/src/npc.rs:292`, `crates/tektomancer-ids/src/ids.rs:114` |
| Household / population | Residents grouped by home; a settlement's population is regenerated on demand from the seed. | `crates/tektomancer-npc/src/population.rs:21`, `crates/tektomancer-npc/src/population.rs:51` |
| Sheet | An NPC's SRD 5.1 character sheet. | `crates/tektomancer-npc/src/sheet/mod.rs:160` |
| Notable | An NPC bound to a society role slot, stored in `society/notables.json`; commoners are not stored. | `crates/tektomancer-npc/src/input.rs:57`, `crates/tektomancer-people/src/files.rs:16` |
| Rank | `SocialRank` from `Dependent` to `Noble`; set by job and tier and raised by any office held; bounds lifestyle. | `crates/tektomancer-npc/src/npc.rs:124`, `crates/tektomancer-npc/src/ranks.rs:17`, `crates/tektomancer-npc/src/ranks.rs:28` |
| Office / role | A notable slot the society layer fixes (`ruler`, `lord`, `reeve`, `captain`, …) with title, building, faction and stat block. Civic offices count toward a per-tier civic cap. | `crates/tektomancer-society/src/roles.rs:27`, `crates/tektomancer-npc/src/ranks.rs:40`, `crates/tektomancer-npc/src/ranks.rs:52` |
| Society | Output of `simulate_society`: realm politics, economy, factions, a simulated history whose outcome is the present, hooks and role slots. | `crates/tektomancer-society/src/lib.rs:111`, `crates/tektomancer-society/src/lib.rs:135` |
| Event | One timeline entry of simulated history (founding, realm formed, accession, war, peace, flood, plague, fire, famine, mine collapse, abandonment, …). | `crates/tektomancer-society/src/history/mod.rs:61` |
| Hook | A short plot hook for the referee, per settlement or realm, at most 5. | `crates/tektomancer-society/src/hooks/mod.rs:32` |
| Faction | A group within one settlement (court, guilds, clergy, watch, criminals, …) with goals, a leader slot, a seat building and pairwise stances. | `crates/tektomancer-society/src/politics/factions.rs:21` |
| Gazetteer | Readable text rendering of a `Society`. | `crates/tektomancer-society/src/gazetteer.rs:1` |
| Language / preset / tongue | A naming language built from a seed and a culture `Preset`; a `Tongue` holds everything needed to rebuild a place's local language. | `crates/tektomancer-names/src/language.rs:59`, `crates/tektomancer-names/src/preset/mod.rs:156`, `crates/tektomancer-names/src/tongue.rs:18` |
| People world | `tektomancer-people`'s view of a world's `society/` directory: plans, notables and populations by settlement. | `crates/tektomancer-people/src/people.rs:29`, `crates/tektomancer-people/src/plans.rs:161` |
| Major event (named) | A history event with a proper `name`, a `backstory` and a `cause_kind` from the closed list `CAUSE_KINDS`; names are unique in the world. | `crates/tektomancer-society/src/history/mod.rs:92`, `crates/tektomancer-society/src/history/mod.rs:102` |
| Causal chain | A flood or war that brings a famine within three years, a famine or war camp a plague within six, then ruins; made by moving a planned event after its cause, never by adding events. | `crates/tektomancer-society/src/history/chains.rs:1` |
| Template family | A key of the embedded history tables with the slots its call site fills; `lint` checks every table against the list. | `crates/tektomancer-society/src/families.rs:11`, `crates/tektomancer-society/src/families.rs:274` |
| Synthetic settlement | The reserved settlement id 0 that `POST /v1/npc/generate` lays out so a requested job exists; never a real settlement. | `crates/tektomancer-npc/src/one/mod.rs:30` |

### Service

| Term | Meaning in Tektomancer | Definition site |
|---|---|---|
| `contract_version` | Version of the per-cell query contract, currently 3 (adds `footpath`, string `built_by`, `land_use`, `realm_id`); clients reject unknown versions. | `crates/tektomancer-server/src/contract/mod.rs:31` |
| `CellSample` | The versioned per-cell record every consumer reads. | `crates/tektomancer-server/src/contract/mod.rs:179` |
| API version | Route prefix `v1`. | `crates/tektomancer-server/src/dto.rs:12` |
| Error code | Stable machine code in every error body (`bad_request`, `out_of_range`, `not_found`, `no_block`, `payload_too_large`, `invalid_layout`, `unsatisfiable`, `resource_limit`, `not_implemented`, `busy`, `internal`, …). | `crates/tektomancer-server/src/error.rs:100` |
| Prefetch | Background refinement of a cell's neighbour rings (radius ≤ 2) queued by `POST /v1/tactical/prefetch`. | `crates/tektomancer-server/src/tactical/prefetch.rs:44`, `crates/tektomancer-server/src/tactical/prefetch.rs:46` |
| Version family | One independently versioned part of the `/v1` surface (`contract_version`, `tactical_format`, `bake_format`, `npc_format`, `gazetteer_format`, …); `WorldInfo.versions` lists the current version of each. | `crates/tektomancer-server/src/versions.rs:24` |
| `server_version` | The `tektomancer-server` build's Cargo package version, in `WorldInfo` and `Health`; tactical, NPC and image bodies come from this build, unlike the world's `arda_version`. | `crates/tektomancer-server/src/versions.rs:16`, `crates/tektomancer-server/src/dto.rs:98` |
| Stability | How firmly a route or schema is frozen: `stable` (frozen for 1.x), `unstable` or `debug`. | `crates/tektomancer-server/src/versions.rs:117` |
| Open enum | An enum that may gain values in a minor release without a version bump; a client maps an unknown value to the listed fallback. | `crates/tektomancer-server/src/versions.rs:123` |
