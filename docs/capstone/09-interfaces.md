---
generated_at_commit: aa6fb7e88970
generated_date: 2026-11-14
capstone_version: 7.0.1
content_hash: bf340a4970c5
paths_covered:
  - ":(top)crates/tektomancer-server/src/**"
  - ":(top)bindings/**"
  - ":(top)crates/tektomancer-town/src/plan/types.rs"
  - ":(top)crates/tektomancer-dungeon/src/lib.rs"
  - ":(top)contract-kit/**"
  - ":(top)Dockerfile"
  - ":(top)tools/docker-entrypoint.sh"
  - ":(top)crates/tektomancer-server/tests/contract_kit.rs"
known_as:
  - "127.0.0.1:8787"
edges:
  produces:
    - { kind: http, name: "GET /v1/health", site: crates/tektomancer-server/src/routes.rs }
    - { kind: http, name: "GET /v1/world", site: crates/tektomancer-server/src/routes.rs, schema: WorldInfo }
    - { kind: http, name: "GET /v1/cell/{gx}/{gy}", site: crates/tektomancer-server/src/routes.rs, schema: CellSample }
    - { kind: http, name: "GET /v1/area/{ax}/{ay}/cells", site: crates/tektomancer-server/src/routes.rs }
    - { kind: http, name: "GET /v1/area/{ax}/{ay}/rivers", site: crates/tektomancer-server/src/routes.rs }
    - { kind: http, name: "GET /v1/area/{ax}/{ay}/lakes", site: crates/tektomancer-server/src/routes.rs }
    - { kind: http, name: "GET /v1/point", site: crates/tektomancer-server/src/routes.rs, schema: PointSample }
    - { kind: http, name: "GET /v1/overview.png", site: crates/tektomancer-server/src/routes.rs }
    - { kind: http, name: "GET /v1/tiles/overview/{z}/{x}/{y}.webp", site: crates/tektomancer-server/src/routes.rs }
    - { kind: http, name: "GET /v1/tiles/overview/{z}/{x}/{y}.png", site: crates/tektomancer-server/src/routes.rs }
    - { kind: http, name: "GET /v1/tiles/relief/{z}/{x}/{y}.webp", site: crates/tektomancer-server/src/routes.rs }
    - { kind: http, name: "POST /v1/npc/population", site: crates/tektomancer-server/src/routes.rs, schema: Population }
    - { kind: http, name: "POST /v1/npc/generate", site: crates/tektomancer-server/src/npc.rs, schema: Npc }
    - { kind: http, name: "GET /v1/npc/occupations", site: crates/tektomancer-server/src/npc.rs, schema: OccupationList }
    - { kind: http, name: "GET /v1/npc/demo", site: crates/tektomancer-server/src/routes.rs }
    - { kind: http, name: "GET /v1/npc/demo/{npc_id}", site: crates/tektomancer-server/src/routes.rs, schema: Npc }
    - { kind: http, name: "GET /v1/npc/{npc_id}", site: crates/tektomancer-server/src/npcs/mod.rs, schema: Npc }
    - { kind: http, name: "GET /v1/npcs", site: crates/tektomancer-server/src/npcs/mod.rs, schema: NpcPage }
    - { kind: http, name: "GET /v1/buildings/{building}/residents", site: crates/tektomancer-server/src/npcs/mod.rs, schema: NpcPage }
    - { kind: http, name: "GET /v1/buildings/{building}/workers", site: crates/tektomancer-server/src/npcs/mod.rs, schema: NpcPage }
    - { kind: http, name: "GET /v1/settlements", site: crates/tektomancer-server/src/people.rs, schema: SettlementList }
    - { kind: http, name: "GET /v1/settlements/{id}", site: crates/tektomancer-server/src/people.rs }
    - { kind: http, name: "GET /v1/settlements/{id}/plan", site: crates/tektomancer-server/src/people.rs }
    - { kind: http, name: "GET /v1/settlements/{id}/npcs", site: crates/tektomancer-server/src/people.rs, schema: SettlementNpcs }
    - { kind: http, name: "GET /v1/gazetteer", site: crates/tektomancer-server/src/gazetteer.rs, schema: Gazetteer }
    - { kind: http, name: "GET /v1/realms", site: crates/tektomancer-server/src/realms.rs, schema: RealmList }
    - { kind: http, name: "GET /v1/realms/{id}", site: crates/tektomancer-server/src/realms.rs, schema: RealmDetail }
    - { kind: http, name: "GET /v1/schema", site: crates/tektomancer-server/src/schema/routes.rs, schema: SchemaIndex }
    - { kind: http, name: "GET /v1/schema/{Name}.json", site: crates/tektomancer-server/src/schema/routes.rs }
    - { kind: http, name: "GET /v1/tactical/layouts", site: crates/tektomancer-server/src/tactical/routes.rs }
    - { kind: http, name: "GET /v1/tactical/layout/{name}", site: crates/tektomancer-server/src/tactical/routes.rs }
    - { kind: http, name: "GET /v1/tactical/layout/{name}.png", site: crates/tektomancer-server/src/tactical/routes.rs }
    - { kind: http, name: "GET /v1/tactical/layout/{name}/tiles/{z}/{x}/{y}.webp", site: crates/tektomancer-server/src/tactical/routes.rs }
    - { kind: http, name: "POST /v1/tactical/render", site: crates/tektomancer-server/src/tactical/routes.rs }
    - { kind: http, name: "GET /v1/tactical/cell/{gx}/{gy}", site: crates/tektomancer-server/src/tactical/world_routes.rs, schema: TacticalBlockDto }
    - { kind: http, name: "GET /v1/tactical/cell/{gx}/{gy}.png", site: crates/tektomancer-server/src/tactical/world_routes.rs }
    - { kind: http, name: "GET /v1/tactical/cell/{gx}/{gy}/scene", site: crates/tektomancer-server/src/tactical/scene.rs, schema: TacticalScene }
    - { kind: http, name: "GET /v1/tactical/cell/{gx}/{gy}/tiles/{z}/{x}/{y}.webp", site: crates/tektomancer-server/src/tactical/world_routes.rs }
    - { kind: http, name: "GET /v1/tactical/window", site: crates/tektomancer-server/src/tactical/world_routes.rs, schema: TacticalBlockDto }
    - { kind: http, name: "GET /v1/tactical/window.png", site: crates/tektomancer-server/src/tactical/world_routes.rs }
    - { kind: http, name: "GET /v1/tactical/window/tiles/{z}/{x}/{y}.webp", site: crates/tektomancer-server/src/tactical/world_routes.rs }
    - { kind: http, name: "GET /v1/tactical/library", site: crates/tektomancer-server/src/tactical/world_routes.rs }
    - { kind: http, name: "GET /v1/tactical/library/asset/{id}.png", site: crates/tektomancer-server/src/tactical/library_asset.rs }
    - { kind: http, name: "POST /v1/tactical/prefetch", site: crates/tektomancer-server/src/tactical/routes.rs, schema: PrefetchAccepted }
    - { kind: http, name: "POST /v1/tactical/bake", site: crates/tektomancer-server/src/tactical/bake_routes.rs, schema: BakeAccepted }
    - { kind: http, name: "GET /v1/tactical/bake/{id}", site: crates/tektomancer-server/src/tactical/bake_routes.rs, schema: BakeStatus }
    - { kind: http, name: "GET /v1/tactical/bake/{id}/tiles/{z}/{x}/{y}.webp", site: crates/tektomancer-server/src/tactical/bake_routes.rs }
    - { kind: http, name: "DELETE /v1/tactical/bake/{id}", site: crates/tektomancer-server/src/tactical/bake_routes.rs }
    - { kind: http, name: "GET /v1/tactical/dungeon", site: crates/tektomancer-server/src/tactical/dungeon.rs, schema: DungeonDto }
    - { kind: http, name: "GET /v1/tactical/dungeon.png", site: crates/tektomancer-server/src/tactical/dungeon.rs }
    - { kind: http, name: "GET /v1/tactical/dungeon/scene", site: crates/tektomancer-server/src/tactical/dungeon.rs, schema: SceneDto }
    - { kind: http, name: "GET /v1/sites", site: crates/tektomancer-server/src/sites/routes.rs, schema: SiteList }
    - { kind: http, name: "GET /v1/sites/{id}", site: crates/tektomancer-server/src/sites/routes.rs, schema: Site }
    - { kind: http, name: "GET /v1/sites/{id}/levels/{n}", site: crates/tektomancer-server/src/sites/routes.rs, schema: SiteLevel }
    - { kind: http, name: "GET /v1/sites/{id}/levels/{n}.png", site: crates/tektomancer-server/src/sites/routes.rs }
    - { kind: http, name: "GET /v1/sites/{id}/levels/{n}/scene", site: crates/tektomancer-server/src/sites/routes.rs, schema: SceneDto }
    - { kind: schema, name: bindings/ts/tektomancer, site: crates/tektomancer-server/src/bindings.rs }
    - { kind: schema, name: bindings/schema, site: crates/tektomancer-server/src/schema/mod.rs }
    - { kind: schema, name: contract-kit, site: contract-kit/manifest.json }
  consumes: []
---

# Interfaces

The only cross-repo surface is `tektomancer-server`'s HTTP API under `/v1` (consumed by the DiceMaster VTT, a sibling repo) and the two committed schema packages generated from the same Rust types. Every route is registered in `router` (`crates/tektomancer-server/src/routes.rs:26-81`) and the nested tactical router (`crates/tektomancer-server/src/tactical/routes.rs:33-63`) (the bake routes merged from `crates/tektomancer-server/src/tactical/bake_routes.rs:35-43`). `apps/viewer` calls the same API from inside this repo (`apps/viewer/src/api/client.ts:57`), so it is not an edge.

## Produces

| Kind | Name | To | Site |
|---|---|---|---|
| http | GET /v1/health | - | `crates/tektomancer-server/src/routes.rs` |
| http | GET /v1/world | - | `crates/tektomancer-server/src/routes.rs` |
| http | GET /v1/cell/{gx}/{gy} | - | `crates/tektomancer-server/src/routes.rs` |
| http | GET /v1/area/{ax}/{ay}/cells | - | `crates/tektomancer-server/src/routes.rs` |
| http | GET /v1/area/{ax}/{ay}/rivers | - | `crates/tektomancer-server/src/routes.rs` |
| http | GET /v1/area/{ax}/{ay}/lakes | - | `crates/tektomancer-server/src/routes.rs` |
| http | GET /v1/point | - | `crates/tektomancer-server/src/routes.rs` |
| http | GET /v1/overview.png | - | `crates/tektomancer-server/src/routes.rs` |
| http | GET /v1/tiles/overview/{z}/{x}/{y}.webp | - | `crates/tektomancer-server/src/routes.rs` |
| http | GET /v1/tiles/overview/{z}/{x}/{y}.png | - | `crates/tektomancer-server/src/routes.rs` |
| http | GET /v1/tiles/relief/{z}/{x}/{y}.webp | - | `crates/tektomancer-server/src/routes.rs` |
| http | POST /v1/npc/population | - | `crates/tektomancer-server/src/routes.rs` |
| http | POST /v1/npc/generate | - | `crates/tektomancer-server/src/npc.rs` |
| http | GET /v1/npc/occupations | - | `crates/tektomancer-server/src/npc.rs` |
| http | GET /v1/npc/demo | - | `crates/tektomancer-server/src/routes.rs` |
| http | GET /v1/npc/demo/{npc_id} | - | `crates/tektomancer-server/src/routes.rs` |
| http | GET /v1/npc/{npc_id} | - | `crates/tektomancer-server/src/npcs/mod.rs` |
| http | GET /v1/npcs | - | `crates/tektomancer-server/src/npcs/mod.rs` |
| http | GET /v1/buildings/{building}/residents | - | `crates/tektomancer-server/src/npcs/mod.rs` |
| http | GET /v1/buildings/{building}/workers | - | `crates/tektomancer-server/src/npcs/mod.rs` |
| http | GET /v1/settlements | - | `crates/tektomancer-server/src/people.rs` |
| http | GET /v1/settlements/{id} | - | `crates/tektomancer-server/src/people.rs` |
| http | GET /v1/settlements/{id}/plan | - | `crates/tektomancer-server/src/people.rs` |
| http | GET /v1/settlements/{id}/npcs | - | `crates/tektomancer-server/src/people.rs` |
| http | GET /v1/gazetteer | - | `crates/tektomancer-server/src/gazetteer.rs` |
| http | GET /v1/realms | - | `crates/tektomancer-server/src/realms.rs` |
| http | GET /v1/realms/{id} | - | `crates/tektomancer-server/src/realms.rs` |
| http | GET /v1/schema | - | `crates/tektomancer-server/src/schema/routes.rs` |
| http | GET /v1/schema/{Name}.json | - | `crates/tektomancer-server/src/schema/routes.rs` |
| http | GET /v1/tactical/layouts | - | `crates/tektomancer-server/src/tactical/routes.rs` |
| http | GET /v1/tactical/layout/{name} | - | `crates/tektomancer-server/src/tactical/routes.rs` |
| http | GET /v1/tactical/layout/{name}.png | - | `crates/tektomancer-server/src/tactical/routes.rs` |
| http | GET /v1/tactical/layout/{name}/tiles/{z}/{x}/{y}.webp | - | `crates/tektomancer-server/src/tactical/routes.rs` |
| http | POST /v1/tactical/render | - | `crates/tektomancer-server/src/tactical/routes.rs` |
| http | GET /v1/tactical/cell/{gx}/{gy} | - | `crates/tektomancer-server/src/tactical/world_routes.rs` |
| http | GET /v1/tactical/cell/{gx}/{gy}.png | - | `crates/tektomancer-server/src/tactical/world_routes.rs` |
| http | GET /v1/tactical/cell/{gx}/{gy}/scene | - | `crates/tektomancer-server/src/tactical/scene.rs` |
| http | GET /v1/tactical/cell/{gx}/{gy}/tiles/{z}/{x}/{y}.webp | - | `crates/tektomancer-server/src/tactical/world_routes.rs` |
| http | GET /v1/tactical/window | - | `crates/tektomancer-server/src/tactical/world_routes.rs` |
| http | GET /v1/tactical/window.png | - | `crates/tektomancer-server/src/tactical/world_routes.rs` |
| http | GET /v1/tactical/window/tiles/{z}/{x}/{y}.webp | - | `crates/tektomancer-server/src/tactical/world_routes.rs` |
| http | GET /v1/tactical/library | - | `crates/tektomancer-server/src/tactical/world_routes.rs` |
| http | GET /v1/tactical/library/asset/{id}.png | - | `crates/tektomancer-server/src/tactical/library_asset.rs` |
| http | POST /v1/tactical/prefetch | - | `crates/tektomancer-server/src/tactical/routes.rs` |
| http | POST /v1/tactical/bake | - | `crates/tektomancer-server/src/tactical/bake_routes.rs` |
| http | GET /v1/tactical/bake/{id} | - | `crates/tektomancer-server/src/tactical/bake_routes.rs` |
| http | GET /v1/tactical/bake/{id}/tiles/{z}/{x}/{y}.webp | - | `crates/tektomancer-server/src/tactical/bake_routes.rs` |
| http | DELETE /v1/tactical/bake/{id} | - | `crates/tektomancer-server/src/tactical/bake_routes.rs` |
| http | GET /v1/tactical/dungeon | - | `crates/tektomancer-server/src/tactical/dungeon.rs` |
| http | GET /v1/tactical/dungeon.png | - | `crates/tektomancer-server/src/tactical/dungeon.rs` |
| http | GET /v1/tactical/dungeon/scene | - | `crates/tektomancer-server/src/tactical/dungeon.rs` |
| http | GET /v1/sites | - | `crates/tektomancer-server/src/sites/routes.rs` |
| http | GET /v1/sites/{id} | - | `crates/tektomancer-server/src/sites/routes.rs` |
| http | GET /v1/sites/{id}/levels/{n} | - | `crates/tektomancer-server/src/sites/routes.rs` |
| http | GET /v1/sites/{id}/levels/{n}.png | - | `crates/tektomancer-server/src/sites/routes.rs` |
| http | GET /v1/sites/{id}/levels/{n}/scene | - | `crates/tektomancer-server/src/sites/routes.rs` |
| schema | bindings/ts/tektomancer | - | `crates/tektomancer-server/src/bindings.rs` |
| schema | bindings/schema | - | `crates/tektomancer-server/src/schema/mod.rs` |
| schema | contract-kit | - | `contract-kit/manifest.json` |

Contract facts shared by every row:

| Fact | Value | Pointer |
|---|---|---|
| Cell contract version | `CONTRACT_VERSION: u32 = 3`; "Clients must reject a version they do not know"; bumped when a field changes meaning, unit or presence | `crates/tektomancer-server/src/contract/mod.rs:4-5`, `crates/tektomancer-server/src/contract/mod.rs:24-31` |
| Contract 3 change | `road` gains `footpath`; `built_by` is a settlement id string; `land_use` and `realm_id` added (null without `society/`) | `crates/tektomancer-server/src/contract/mod.rs:26-30` |
| `contract_version` emitted in | `Health` (`routes.rs:202`), `WorldInfo` (`dto.rs:112`), `CellSample` (`contract/convert.rs:203`), `PointSample` (`query.rs:338`), `AreaCells` (`columnar.rs:271`), `AreaRivers` (`routes.rs:282`), `AreaLakes` (`routes.rs:298`) | `crates/tektomancer-server/src/` |
| Versions in TS | `export const API_VERSION` and one constant per version family (`CONTRACT_VERSION`, `TACTICAL_FORMAT`, …) written into `index.ts` | `crates/tektomancer-server/src/bindings.rs:67-75` |
| Version families | `WorldInfo.versions` (`VersionsDto`) lists every family; `WorldInfo.server_version` and `Health.server_version` name the serving build, `WorldInfo.arda_version` the generator that wrote the world; policy, stability per route and the schema freeze guard in [versioning.md](versioning.md) | `crates/tektomancer-server/src/versions.rs` |
| API version | `API_VERSION = "v1"`; every route nests under `/v1` | `crates/tektomancer-server/src/dto.rs:12`, `crates/tektomancer-server/src/routes.rs:77` |
| Tactical envelope versions | `TACTICAL_FORMAT = 1`, `LAYOUT_SCHEMA = 1`, `SCENE_FORMAT = TACTICAL_FORMAT` | `crates/tektomancer-server/src/tactical/dto.rs:95-97`, `crates/tektomancer-server/src/tactical/scene.rs:25` |
| Unknown path | 404 `not_found` "every endpoint lives under /v1" | `crates/tektomancer-server/src/routes.rs:229-231` |
| Error body | every 4xx/5xx is `ApiError { error: ApiErrorBody }`; 501 from unready tactical sources is `NotYetError` (adds `planned_source`) | `crates/tektomancer-server/src/error.rs:80-100` |
| Error codes | `ServerError::classify` maps variants to status and code | `crates/tektomancer-server/src/error.rs:121-156` |
| CORS | only `http(s)://localhost`, `127.0.0.1`, `[::1]` origins; methods GET/HEAD/POST/DELETE/OPTIONS; exposes `ETag`, `X-Tektomancer-Cache`, `X-Tektomancer-Sheet-Mapping` | `crates/tektomancer-server/src/routes.rs:85-130` |
| Image caching | strong `ETag` (BLAKE3 of bytes), `304` on `If-None-Match`, `Cache-Control: no-cache` | `crates/tektomancer-server/src/routes.rs:166-202`, `crates/tektomancer-server/src/tactical/routes.rs:179-207` |
| Sheet mapping | with `--sheet-mapping`, every NPC-bearing body is reshaped and carries `X-Tektomancer-Sheet-Mapping`; the `Npc` schemas then no longer apply | `crates/tektomancer-server/src/sheet_map/mod.rs:265-279`, `crates/tektomancer-server/src/schema/mod.rs:185` |
| Bind address | `--host` default `127.0.0.1`, `--port` default `8787` | `crates/tektomancer-server/src/main.rs:24-29` |
| Deploy config | `Dockerfile` builds `tektomancer` and `tektomancer-server` (`cargo build --release --locked -p tektomancer-cli -p tektomancer-server`), runs `ENTRYPOINT ["tektomancer-entrypoint"]` (`tools/docker-entrypoint.sh`: with no arguments it serves `/worlds/world` on `0.0.0.0:8787`), `EXPOSE 8787` and a `HEALTHCHECK` running `tektomancer-server --probe`; no compose, Kubernetes or ingress files name the server | `Dockerfile:21`, `Dockerfile:34-43`, `tools/docker-entrypoint.sh:9-22` |
| Authentication | none; no auth layer in the router | `crates/tektomancer-server/src/routes.rs:26-81` |

### GET /v1/health

Type `Health` (`crates/tektomancer-server/src/dto.rs:144`).

| Field | Type | Required |
|---|---|---|
| status | String | yes |
| contract_version | u32 | yes |
| seed | String | yes |
| server_version | String | yes |

### GET /v1/world

Model: WorldInfo

### GET /v1/cell/{gx}/{gy}

Model: CellSample

### GET /v1/area/{ax}/{ay}/cells

Type `AreaCells` (`crates/tektomancer-server/src/columnar.rs:198`) as `application/json` (default, `?format=json`); `?format=bin` returns the same body as `application/octet-stream` in the `ARDACOLS` v2 layout (`crates/tektomancer-server/src/columnar.rs:244-248`, `crates/tektomancer-server/src/routes.rs:263-285`).

| Field | Type | Required |
|---|---|---|
| contract_version | u32 | yes |
| ax | i32 | yes |
| ay | i32 | yes |
| gx0 | u32 | yes |
| gy0 | u32 | yes |
| width | u32 | yes |
| height | u32 | yes |
| legend | Legend | yes |
| columns | AreaColumns | yes |

### GET /v1/area/{ax}/{ay}/rivers

Type `AreaRivers` (`crates/tektomancer-server/src/dto.rs:225`).

| Field | Type | Required |
|---|---|---|
| contract_version | u32 | yes |
| ax | i32 | yes |
| ay | i32 | yes |
| rivers | Vec<RiverDto> | yes |

### GET /v1/area/{ax}/{ay}/lakes

Type `AreaLakes` (`crates/tektomancer-server/src/dto.rs:238`).

| Field | Type | Required |
|---|---|---|
| contract_version | u32 | yes |
| ax | i32 | yes |
| ay | i32 | yes |
| lakes | Vec<LakeDto> | yes |

### GET /v1/point

Model: PointSample

### GET /v1/overview.png

Response `image/png` (`crates/tektomancer-server/src/overview/routes.rs:41-53`). Query parameters:

| Field | Type | Required | Notes |
|---|---|---|---|
| quality | u32 | no | long edge in px, 512 doubling up to `--max-overview-px` (`crates/tektomancer-server/src/overview.rs:127-147`) |
| style | String | no | `atlas` (default), `classic`, `atlas-oblique` (`crates/tektomancer-server/src/overview/options.rs:9-34`) |
| overlay | String | no | `society` or `none`; default `society` when the world has `society/` (never with `atlas-oblique`); `society` without society files or with oblique is 400 |

### GET /v1/tiles/overview/{z}/{x}/{y}.webp

Response `image/webp`; `z` above 31 is 404 (`crates/tektomancer-server/src/overview/routes.rs:69-92`). Query parameters:

| Field | Type | Required | Notes |
|---|---|---|---|
| oblique | 0 or 1 | no | serves the oblique pyramid |
| overlay | String | no | `society` or `none`; as on `/v1/overview.png` (`overlay`, `crates/tektomancer-server/src/overview/routes.rs:59-61`) |
| labels | 0 or 1 | no | default 1; `0` leaves the gazetteer's names off the tile; other values are 400 (`flag`, `crates/tektomancer-server/src/routes.rs:187-196`) |

### GET /v1/tiles/overview/{z}/{x}/{y}.png

Response `image/png`; same handler and parameters as the `.webp` form (`crates/tektomancer-server/src/overview/routes.rs:69-92`).

| Field | Type | Required | Notes |
|---|---|---|---|
| oblique | 0 or 1 | no | serves the oblique pyramid |
| overlay | String | no | `society` or `none`; as on `/v1/overview.png` |
| labels | 0 or 1 | no | as on the `.webp` form |

### GET /v1/tiles/relief/{z}/{x}/{y}.webp

Response `image/webp`, mid-zoom relief past the overview's native zoom (`crates/tektomancer-server/src/overview/routes.rs:107-107`).

| Field | Type | Required | Notes |
|---|---|---|---|
| z, x, y | u32 path segments | yes | `{y}` must end in `.webp` |
| labels | 0 or 1 | no | default 1; `0` omits the gazetteer's names |

### POST /v1/npc/population

Model: Population

Request body: `PopulationRequest` (`crates/tektomancer-server/src/npc_dto/mod.rs:327`), limited to `MAX_BODY_BYTES` (`crates/tektomancer-server/src/routes.rs:44-48`, `crates/tektomancer-server/src/npc.rs:228-247`).

### POST /v1/npc/generate

Model: Npc

Request body: `GenerateNpcRequest` (`crates/tektomancer-server/src/npc_dto/mod.rs:340`; wire struct `crates/tektomancer-server/src/npc.rs:41`), every field optional, unknown fields refused, at most `MAX_GENERATE_BODY_BYTES` = 16 KiB (`crates/tektomancer-server/src/npc.rs:35`), `Content-Type: application/json` required (415). Handler `generate_route` (`crates/tektomancer-server/src/npc.rs:257`) converts it to `tektomancer_npc::OneRequest` (`settlement_id` resolved through `tektomancer_people::World::profile`) and calls `tektomancer_npc::generate_one` with the served world seed; the response goes through `AppState::npc_response(.., NpcAt::Root)`, so `--sheet-mapping` applies. Nothing is stored; `id`, `home_building` and `household` are synthetic (settlement 0) and never resolve.

| Field | Type | Required | Notes |
|---|---|---|---|
| seed | String | no | decimal u64 salt, default `"0"` |
| job | String | no | `occupations.json` job key |
| office | String | no | `occupations.json` office kind |
| rank | SocialRank | no | |
| ancestry | String | no | SRD race key |
| sex | Sex | no | |
| tier | Tier | no | default: borrowed, else village, else smallest tier with the job |
| culture | String | no | `cultures.json` key |
| settlement_id | String | no | decimal id; 404 unknown or without `society/` |
| notable | bool | no | |

400 `bad_request` (malformed seed or id, unknown field or key, a rank or tier the job lacks), 404 `not_found`, 413, 415, 422 `unsatisfiable`.

### GET /v1/npc/occupations

Model: OccupationList

Handler `occupations_route` (`crates/tektomancer-server/src/npc.rs:274`) serves `tektomancer_npc::occupations()` (`crates/tektomancer-npc/src/one/catalog.rs`): the keys `POST /v1/npc/generate` takes as `job` and `office`. No world work and no query parameters; the body is the same on every world. Type `OccupationList` (`crates/tektomancer-server/src/npc_dto/occupations.rs`).

| Field | Type | Required | Notes |
|---|---|---|---|
| occupations | Occupation[] | yes | every job, then every office, each in key order |
| occupations[].key | String | yes | the `job` or `office` value of `GenerateNpcRequest` |
| occupations[].kind | OccupationKind | yes | `job` or `office`; `(kind, key)` is unique |
| occupations[].label | String | yes | job title, or office title without its place |
| occupations[].label_female | String \| null | yes | a job's female title |
| occupations[].category | JobCategory \| null | yes | jobs only |
| occupations[].tiers | OccupationTier[] | yes | `{tier: Tier, rank: SocialRank}`, smallest tier first: a job's accepted tiers and rank in each; an office's four tiers and lowest holder rank |

### GET /v1/npc/demo

Type `NpcDemo` (`crates/tektomancer-server/src/npc_dto/mod.rs:386`; wire struct `crates/tektomancer-server/src/npc.rs:88`).

| Field | Type | Required |
|---|---|---|
| world_seed | String | yes |
| settlement | SettlementProfile | yes |
| buildings | Vec<BuildingSpec> | yes |
| population | Population | yes |

### GET /v1/npc/demo/{npc_id}

Model: Npc

### GET /v1/npc/{npc_id}

Model: Npc

Optional `?settlement=`; `{npc_id}` is an id or a `<settlement>.<building>.<index>` reference (`crates/tektomancer-server/src/npcs/mod.rs:166-221`).

### GET /v1/npcs

Model: NpcPage

Query: `settlement`, `building`, `job`, `realm`, `notable`, `limit`, `cursor` (`crates/tektomancer-server/src/npcs/mod.rs:64-105`).

### GET /v1/buildings/{building}/residents

Model: NpcPage

### GET /v1/buildings/{building}/workers

Model: NpcPage

### GET /v1/settlements

Model: SettlementList

Built as ad-hoc JSON `{ "format_version": 1, "settlements": [...] }` filtered by `?tier=` and `?realm=`, at most `MAX_LISTED = 20_000` records (`crates/tektomancer-server/src/people.rs:28`, `crates/tektomancer-server/src/npcs/mod.rs:116-134`).

### GET /v1/settlements/{id}

Schema type `SettlementDetail` (`crates/tektomancer-server/src/schema/bodies.rs:29`); the handler builds it as ad-hoc JSON (`crates/tektomancer-server/src/realms.rs:100-114`).

| Field | Type | Required | Notes |
|---|---|---|---|
| record | tektomancer_settle::model::Settlement | yes | |
| society | Option<tektomancer_society::SettlementSociety> | no | `null` when the society layer has none |

### GET /v1/settlements/{id}/plan

Type `tektomancer_town::TownPlan` (`crates/tektomancer-town/src/plan/types.rs:310`), serialised as is (`crates/tektomancer-server/src/people.rs:91-104`); 404 when the settlement has no plan.

| Field | Type | Required | Notes |
|---|---|---|---|
| site | SettlementId | yes | |
| name | String | yes | |
| tier | Tier | yes | |
| culture | String | yes | |
| seed | u64 | yes | JSON string |
| base_height_m | f64 | yes | |
| water_level_m | f64 | yes | |
| focal | Focal | yes | |
| streets | Vec<Street> | yes | |
| bridges | Vec<Bridge> | no | serde default |
| square | Option<MarketSquare> | no | |
| plots | Vec<Plot> | yes | |
| districts | Vec<(DistrictKind, Vec<PlotId>)> | yes | |
| wall | Option<TownWall> | no | |
| castle | Option<CastleWard> | no | |
| buildings | Vec<Building> | yes | |
| notes | Vec<String> | yes | |
| fabric | Fabric | no | serde default |

### GET /v1/settlements/{id}/npcs

Model: SettlementNpcs

### GET /v1/gazetteer

Model: Gazetteer

Handler `get` (`crates/tektomancer-server/src/gazetteer.rs:52`), filters in `filter` (`crates/tektomancer-server/src/gazetteer.rs:21-52`). Typed `GazetteerList { format_version: 1, features: [GazetteerFeature | GazetteerPoint] }`: the natural features of `society/gazetteer.json` in file order, then the settlements by id as points (`kind` `hamlet`..`city`, `at_m`, `rank` 5..2). Query parameters:

| Field | Type | Required | Notes |
|---|---|---|---|
| kind | String | no | comma list (`sea`, `lake`, `range`, `city`, ...); unknown kind is 400 |
| bbox | String | no | `x0,y0,x1,y1` in metres with `x0 <= x1` and `y0 <= y1`; else 400 |
| min_rank | u32 | no | 1 to 5, keeps rank at most this |

404 `not_found` without `society/` or `gazetteer.json`.

### GET /v1/realms

Model: RealmList

Typed `RealmList { format_version: 1, realms: RealmSummary[] }` in id order, at most `MAX_LISTED` entries (`crates/tektomancer-server/src/realms.rs`). Summaries omit `borders`; `style`, `rank`, `government_label` and `ruler` are absent when `society.json` does not exist. 404 `not_found` without `society/`.

### GET /v1/realms/{id}

Model: RealmDetail

| Field | Type | Required | Notes |
|---|---|---|---|
| record | tektomancer_settle::realms::Realm | yes | with `borders` |
| politics | Option<tektomancer_society::RealmSociety> | no | `null` before `tektomancer society build` |
| relations | Vec<tektomancer_society::politics::relations::Relation> | yes | those involving the id |
| events | Vec<tektomancer_society::history::Event> | yes | those listing the id in `realms` |
| reigns | Vec<tektomancer_society::history::Reign> | yes | of this realm |

404 `not_found` for an unknown id, 400 `bad_request` for a non-numeric one.

### GET /v1/schema

Model: SchemaIndex

Response `application/json`, the committed `bindings/schema/index.json` (`crates/tektomancer-server/src/schema/routes.rs:34-39`); type `SchemaIndex` with `SchemaIndexEntry` items (`crates/tektomancer-server/src/schema/mod.rs`, `index()` builds it).

| Field | Type | Required | Notes |
|---|---|---|---|
| format_version | u32 | yes | `INDEX_FORMAT = 1` |
| api_version | String | yes | `"v1"` |
| dialect | String | yes | JSON Schema draft 2020-12 |
| note | String | yes | sheet-mapping caveat |
| schemas | Vec<SchemaIndexEntry> `{ name, url, routes }` | yes | one per catalog entry, `SchemaIndex` itself included |

### GET /v1/schema/{Name}.json

Response `application/schema+json`, `Cache-Control: public, max-age=3600`, one committed file from `bindings/schema/` byte for byte; 404 for a name without `.json` or not in the catalog (`crates/tektomancer-server/src/schema/routes.rs:11-51`).

| Field | Type | Required | Notes |
|---|---|---|---|
| Name | path segment | yes | a `catalog!` name (`crates/tektomancer-server/src/schema/mod.rs:110-161`) |

### GET /v1/tactical/layouts

Type `TacticalLayouts` (`crates/tektomancer-server/src/tactical/dto.rs:14`).

| Field | Type | Required |
|---|---|---|
| world_seed | String | yes |
| library_version | String | yes |
| ppsq_options | Vec<u32> | yes |
| default_ppsq | u32 | yes |
| layouts | Vec<TacticalLayoutSummary> | yes |

### GET /v1/tactical/layout/{name}

A built-in `tektomancer_tactical::TacticalLayout`, described by `TacticalLayoutDto` (`crates/tektomancer-server/src/tactical/dto.rs:102`); `Cache-Control: no-cache` (`crates/tektomancer-server/src/tactical/routes.rs:219-219`).

| Field | Type | Required | Notes |
|---|---|---|---|
| name | String | yes | |
| width | u32 | yes | |
| height | u32 | yes | |
| squares | Vec<SquareDto> | yes | row-major |
| walls | Vec<WallSegmentDto> | no | serde default |
| placements | Vec<PlacementDto> | no | serde default |
| lights | Vec<LightSourceDto> | no | serde default |
| origin | Option<[i64; 2]> | no | omitted when none |

### GET /v1/tactical/layout/{name}.png

Response `image/png` with `ETag`, `X-Tektomancer-Cache`, `Server-Timing` (`crates/tektomancer-server/src/tactical/routes.rs:219-219`). Query parameters:

| Field | Type | Required | Notes |
|---|---|---|---|
| ppsq | u32 | no | 64, 96 or 128 (default 128) (`crates/tektomancer-server/src/tactical/mod.rs:58-60`) |
| grid | 0 or 1 | no | |

### GET /v1/tactical/layout/{name}/tiles/{z}/{x}/{y}.webp

Response `image/webp` (`crates/tektomancer-server/src/tactical/routes.rs:251-306`). Query parameters:

| Field | Type | Required | Notes |
|---|---|---|---|
| ppsq | u32 | no | 64, 96 or 128 |
| grid | 0 or 1 | no | |

### POST /v1/tactical/render

Request: a `TacticalLayoutDto` JSON body with `Content-Type: application/json` (else 415), bounded by `max_body_bytes`; response `image/png` (`crates/tektomancer-server/src/tactical/routes.rs:308-346`). Query parameters:

| Field | Type | Required | Notes |
|---|---|---|---|
| ppsq | u32 | no | 64, 96 or 128 |
| grid | 0 or 1 | no | |
| origin | String | no | `X,Y` in world squares; only this route accepts it |

### GET /v1/tactical/cell/{gx}/{gy}

Model: TacticalBlockDto

Query: `ppsq` (64/96/128 or 16/32), `grid`, `demo_overlays`, `demo_at`, `world_grade` (`crates/tektomancer-server/src/tactical/world_routes.rs:65-83`, `crates/tektomancer-server/src/tactical/world_routes.rs:140-167`).

### GET /v1/tactical/cell/{gx}/{gy}.png

Response `image/png`, same handler as the JSON form (`crates/tektomancer-server/src/tactical/world_routes.rs:140-167`).

| Field | Type | Required | Notes |
|---|---|---|---|
| ppsq | u32 | no | 64, 96, 128, 16 or 32 (default 128) |
| grid | 0 or 1 | no | |
| demo_overlays | 0 or 1 | no | |
| demo_at | String | no | `GX,GY` |
| world_grade | 0 or 1 | no | |

### GET /v1/tactical/cell/{gx}/{gy}/scene

Model: TacticalScene

Query: `time` = `day` (default) or `night`, plus the cell options (`crates/tektomancer-server/src/tactical/scene.rs:169-197`).

### GET /v1/tactical/cell/{gx}/{gy}/tiles/{z}/{x}/{y}.webp

Response `image/webp` (`crates/tektomancer-server/src/tactical/world_routes.rs:169-192`).

| Field | Type | Required | Notes |
|---|---|---|---|
| ppsq | u32 | no | 64, 96, 128, 16 or 32 (default 128) |
| grid | 0 or 1 | no | |
| world_grade | 0 or 1 | no | |

### GET /v1/tactical/window

Model: TacticalBlockDto

Query: `gx0,gy0,w,h` in cells (`w`, `h` 1..=3) or `gsx,gsy,w,h` in squares (1..=192); `ppsq` default 32 (`crates/tektomancer-server/src/tactical/world_routes.rs:37-39`, `window_request`, `window`). `tiles` describes the pyramid served by `GET /v1/tactical/window/tiles/{z}/{x}/{y}.webp` with the same query.

### GET /v1/tactical/window.png

Response `image/png` (`crates/tektomancer-server/src/tactical/world_routes.rs:288-294`).

| Field | Type | Required | Notes |
|---|---|---|---|
| gx0, gy0 | u32 | no | cell window origin (with `w`, `h` 1..=3) |
| gsx, gsy | u32 | no | square window origin (with `w`, `h` 1..=192) |
| w, h | u32 | yes | |
| ppsq | u32 | no | default 32 |
| grid | 0 or 1 | no | |
| world_grade | 0 or 1 | no | |

### GET /v1/tactical/window/tiles/{z}/{x}/{y}.webp

Response `image/webp`: 512 px lossless tiles cut from the `/window.png` render of the same query, `z = max_zoom` the full render; 404 outside the pyramid or for a tile not named `{y}.webp` (`window_tile` in `crates/tektomancer-server/src/tactical/world_routes.rs`). Query as `GET /v1/tactical/window.png`; the `tiles` block of `GET /v1/tactical/window` describes the pyramid.

| Field | Type | Required | Notes |
|---|---|---|---|
| z, x, y | u32 | yes | path segments; `y` carries the `.webp` suffix; `z = max_zoom` is the full render |
| gx0, gy0 | u32 | no | cell window origin (with `w`, `h` 1..=3) |
| gsx, gsy | u32 | no | square window origin (with `w`, `h` 1..=192) |
| w, h | u32 | yes | |
| ppsq | u32 | no | default 32 |
| grid | 0 or 1 | no | |
| world_grade | 0 or 1 | no | |

### GET /v1/tactical/library

Type `TacticalLibraryDto` (`crates/tektomancer-server/src/tactical/library_dto.rs:13`).

| Field | Type | Required |
|---|---|---|
| library | String | yes |
| library_version | String | yes |
| pixels_per_square | u32 | yes |
| grounds | Vec<GroundKeyDto> | yes |
| wall_kits | Vec<WallKitDto> | yes |
| assets | Vec<LibraryAssetDto> | yes |
| effects | Vec<EffectDto> | no (omitted when empty) |

`EffectDto` is `{ id, kind, footprint, tags, variants }`: one entry per effect set (`effect.frost`, `kind` `texture` or `decal`, 2 x 2 squares), whose images are `{id}.{n}.png` for `n < variants`. Added with 1.0 task 05; additive, so no version bump (logic/16 §api-versioning).

### GET /v1/tactical/library/asset/{id}.png

| Field | Type | Required | Notes |
|---|---|---|---|
| id | String (path) | yes | asset id: lowercase letters, digits, `_` and `.`, no empty part, at most 96 bytes; registered as `/library/asset/{file}` with `file` = `<id>.png` |

Response `image/png`: the image of any asset id in the loaded stacked library (`library_asset::asset_png`, `crates/tektomancer-server/src/tactical/library_asset.rs`), RGB when fully opaque and RGBA otherwise. Strong `ETag`, `Cache-Control: no-cache`, `304` on `If-None-Match`. 400 `bad_request` for a malformed id, 404 `not_found` for an unknown one.

### POST /v1/tactical/prefetch

Model: PrefetchAccepted

Request body `PrefetchRequest` (`crates/tektomancer-server/src/tactical/prefetch_dto.rs:10`); answers `202 Accepted` at once (`crates/tektomancer-server/src/tactical/routes.rs:66-92`).

### POST /v1/tactical/bake

Model: BakeAccepted

Request body `BakeRequest` (`crates/tektomancer-server/src/tactical/bake_dto.rs:15`; handler `submit`, `crates/tektomancer-server/src/tactical/bake_routes.rs:45-77`), `application/json` only (415), at most `max_body_bytes`, unknown fields refused; checked by `Tactical::check_bake` (`crates/tektomancer-server/src/tactical/bake_render.rs:24`) and queued by `Baker::submit` (`crates/tektomancer-server/src/tactical/bake.rs`). Answers `202 Accepted` (`200` once the job is `done` or `failed`) with `Location: status_url`; 503 `busy` when 8 jobs wait; 501 with `--bake-workers 0`.

| Field | Type | Required |
|---|---|---|
| format_version | `u32` | yes |
| job_id | `String` (32 hex digits) | yes |
| state | BakeState (`queued`, `running`, `done`, `failed`) | yes |
| status_url | `String` | yes |

Request body fields (`BakeRequest`, `crates/tektomancer-server/src/tactical/bake_dto.rs:15-35`):

| Field | Type | Required | Notes |
|---|---|---|---|
| format_version | u32 | no | `1` when present |
| gx, gy | u32 | yes | cell column and row |
| ppsq | u32 | no | 64, 96 or 128 (default 128) |
| world_grade | bool | no | as `?world_grade=1` on the cell route (default false) |
| layout | TacticalLayoutDto | yes | exactly 64 x 64 squares with `origin` equal to `[gx * 64, gy * 64]` (422 `invalid_layout` otherwise) |

### GET /v1/tactical/bake/{id}

Model: BakeStatus

`Cache-Control: no-store` (`BAKE_CACHE_CONTROL`, `crates/tektomancer-server/src/tactical/bake_routes.rs:32`, handler `status` at `crates/tektomancer-server/src/tactical/bake_routes.rs:79-89`); 404 `not_found` for unknown, deleted or evicted jobs (`Baker::status`, `crates/tektomancer-server/src/tactical/bake.rs:227`). The tiles and the delete have their own sections below.

| Field | Type | Required |
|---|---|---|
| format_version | `u32` | yes |
| job_id | `String` | yes |
| state | BakeState | yes |
| gx, gy | `u32` | yes |
| origin_gs | `[i64; 2]` | yes |
| world_grade | `bool` | yes |
| tiles | Option<TacticalTilesDto> | yes (null until done) |
| tile_count | `u32` | yes |
| total_bytes | `u32` | yes |
| error | Option<ApiErrorBody> | yes (null unless failed) |

### GET /v1/tactical/bake/{id}/tiles/{z}/{x}/{y}.webp

Response `image/webp`, one 512 px lossless tile of the pyramid `BakeStatus.tiles` describes, with a strong `ETag`, `If-None-Match` answered `304` and `Cache-Control: no-store` (handler `tile`, `crates/tektomancer-server/src/tactical/bake_routes.rs:99-111`). 404 `not_found` for an unknown id, a job not yet `done`, a tile outside the pyramid, or a last segment not ending in `.webp` (`Baker::tile`, `crates/tektomancer-server/src/tactical/bake.rs:241-256`).

| Field | Type | Required | Notes |
|---|---|---|---|
| id | String | yes | path segment, the `job_id` of `POST /v1/tactical/bake` |
| z, x, y | u32 | yes | path segments; `y` carries the `.webp` suffix; no query parameters |

### DELETE /v1/tactical/bake/{id}

Answers `204 No Content` with no body and frees the job and its tiles; a queued job is dropped and a running job's result is discarded when it finishes (handler `delete`, `crates/tektomancer-server/src/tactical/bake_routes.rs:91-97`; `Baker::delete`, `crates/tektomancer-server/src/tactical/bake.rs:261-273`). 404 `not_found` for an unknown, already deleted or evicted id. CORS allows `DELETE` from localhost origins (`crates/tektomancer-server/src/routes.rs:128-134`).

| Field | Type | Required | Notes |
|---|---|---|---|
| id | String | yes | path segment, the `job_id` of `POST /v1/tactical/bake` |

### GET /v1/tactical/dungeon

Model: DungeonDto

The handler serialises `tektomancer_dungeon::Dungeon` (`crates/tektomancer-dungeon/src/lib.rs`), described by the mirror `DungeonDto` (`crates/tektomancer-server/src/tactical/dungeon_dto.rs`); level chosen by `?seed=` or `?gx=&gy=`, `kind` = `dungeon`|`cave`, `w`/`h` default 48 × 36 (`crates/tektomancer-server/src/tactical/dungeon.rs:34-129`). `params.seed` is a decimal string (`tektomancer_ids::u64_str`).

| Field | Type | Required |
|---|---|---|
| params | DungeonParamsDto `{ seed: String, kind, width, height }` | yes |
| layout | TacticalLayoutDto | yes |
| rules | RulesSidecarDto | yes |
| rooms | Vec<DungeonRoomDto> | yes |
| doors | Vec<DungeonDoorDto> | yes |
| exits | Vec<DungeonExitDto> | yes |

### GET /v1/tactical/dungeon.png

Response `image/png` (`crates/tektomancer-server/src/tactical/dungeon.rs:150-166`).

| Field | Type | Required | Notes |
|---|---|---|---|
| seed | u64 | no | or `gx` + `gy` |
| gx, gy | u32 | no | world cell |
| kind | String | no | `dungeon` or `cave` |
| w, h | u32 | no | default 48 × 36 |
| ppsq | u32 | no | 64, 96 or 128 |
| grid | 0 or 1 | no | |

### GET /v1/tactical/dungeon/scene

Model: SceneDto

A `tektomancer_scene::Scene`, described by `SceneDto` (`crates/tektomancer-server/src/tactical/scene_dto.rs:227`); same level parameters as `/dungeon` (`crates/tektomancer-server/src/tactical/dungeon.rs:129-147`).

| Field | Type | Required | Notes |
|---|---|---|---|
| format_version | u32 | yes | |
| name | String | yes | |
| width | u32 | yes | |
| height | u32 | yes | |
| seed | String | yes | |
| library | String | yes | |
| library_version | String | yes | |
| movement | Runs<MovementDto> | yes | |
| climb | Runs<u8> | yes | |
| cover | Runs<CoverLevelDto> | yes | |
| obscured | Runs<ObscurementDto> | yes | |
| elevation_ft | Runs<i16> | yes | |
| water_depth_ft | Runs<u8> | yes | |
| walls | Vec<SceneWallDto> | yes | |
| vision_blockers | Vec<VisionBlockerDto> | yes | |
| lights | Vec<SceneLightDto> | yes | |
| regions | Vec<RegionDto> | yes | |
| spawn_hints | SpawnHintsDto | yes | |
| tokens | Vec<TokenSlotDto> | yes | |
| origin_gs | Option<[i64; 2]> | no | omitted when none |

### GET /v1/sites

Model: SiteList

Dungeon and cave sites placed at server open (logic/18 §site-place); `?bbox=x0,y0,x1,y1` in whole metres keeps sites whose entrance square lies in the box, `?kind=dungeon|cave` filters (`crates/tektomancer-server/src/sites/routes.rs:52`). Family `site_format` 1.

### GET /v1/sites/{id}

Model: Site

`id` is a decimal string; 404 `not_found` for an unknown one (`crates/tektomancer-server/src/sites/routes.rs:99`).

### GET /v1/sites/{id}/levels/{n}

Model: SiteLevel

Level `n` from 1; `dungeon` equals the `GET /v1/tactical/dungeon` body for the level's seed, kind and size; `links` state the chain, `traps` the SRD 5.1 sample traps placed (logic/18 §site-links, §site-traps; `crates/tektomancer-server/src/sites/routes.rs:140`).

### GET /v1/sites/{id}/levels/{n}.png

Response `image/png`: the level, secret doors drawn as wall, no trap painted, the deepest level's stairs down sealed (logic/18 §site-image; `crates/tektomancer-server/src/sites/routes.rs:185`).

| Field | Type | Required | Notes |
|---|---|---|---|
| ppsq | u32 | no | 64, 96 or 128 |
| grid | 0 or 1 | no | |

### GET /v1/sites/{id}/levels/{n}/scene

Model: SceneDto

The level's scene, built with the seed its image is drawn with (`crates/tektomancer-server/src/sites/routes.rs:215`).

### bindings/ts/tektomancer

ts-rs TypeScript declarations of every wire type, committed under `bindings/ts/tektomancer/` (`crates/tektomancer-server/src/bindings.rs`); `cargo test -p tektomancer-server bindings` fails when stale, `TEKTOMANCER_BLESS_BINDINGS=1` rewrites them (`crates/tektomancer-server/src/bindings.rs:1-5`). No `package.json`; consumers import the files directly.

| Field | Type | Required | Notes |
|---|---|---|---|
| CONTRACT_VERSION | number const | yes | `index.ts`, the first constant of `VersionsDto::current().entries()` (`crates/tektomancer-server/src/bindings.rs:68-75`) |
| API_VERSION | string const | yes | `index.ts` (`crates/tektomancer-server/src/bindings.rs:67`) |
| `export type { <Name> }` | type re-export | yes | one per exported type in `exported!` (`crates/tektomancer-server/src/bindings.rs:54-85`) |

### bindings/schema

JSON Schema (draft 2020-12) files, one `<Name>.json` per body plus `index.json`, generated with schemars from the same Rust types and served by `GET /v1/schema` (`crates/tektomancer-server/src/schema/mod.rs:1-11`, `crates/tektomancer-server/src/schema/mod.rs:23`); `bindings/schema-baseline/v1/` holds the frozen copy the freeze guard compares against (`versioning.md`); a schema's name equals the TypeScript type name.

| Field | Type | Required | Notes |
|---|---|---|---|
| `<Name>.json` | JSON Schema document | yes | one per `catalog!` entry, 45 entries (`crates/tektomancer-server/src/schema/mod.rs:110-161`) |
| index.json | object | yes | see `GET /v1/schema` |

### contract-kit

Golden responses of the canonical world (seed 42, MICRO, fine terrain, society) for the stable routes, plus a live checker; `contract-kit/manifest.json` carries `kit_format` 1, the fixture identity (`arda_version`, `server_version`, BLAKE3 of `world.json`, `library_version`, `contract_version`) and one entry per case (`contract-kit/manifest.json:1-12`, `contract-kit/README.md:1-24`). `contract-kit/check.mjs` (Node 22, standard library only) replays the cases against a running server; `crates/tektomancer-server/tests/contract_kit.rs` replays them in-process and fails when a stable route of [versioning.md](versioning.md) has no case (`TEKTOMANCER_BLESS_CONTRACT=1` re-records).

| Field | Type | Required | Notes |
|---|---|---|---|
| manifest.json | JSON | yes | kit format, fixture identity, cases |
| golden/ | JSON bodies | yes | responses byte for byte as served; large bodies and images are stored as SHA-256 and size |
| requests/ | JSON bodies | yes | bodies the `POST` cases send (`npc-generate`, `npc-population`, `tactical-bake`, `tactical-prefetch`) |
| world.txt | text | yes | `<path>  <blake3>` of every file of the canonical world |

## Consumes

| Kind | Name | From | Site |
|---|---|---|---|

None found. No Rust crate depends on an HTTP client (`reqwest`, `ureq` absent from `crates/*/Cargo.toml`); the only outbound network call is `tools/art-gen/slopify.mjs:31`, which talks to an external image-generation vendor (covered in `05-dependencies.md`), not a sibling repo.
