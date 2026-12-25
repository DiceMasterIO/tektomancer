//! The published JSON Schemas (logic/16 §api-schema, §api-bindings).

use crate::http::{ask, get, plain, runtime, settled};
use crate::society::world::workspace;
use axum::response::IntoResponse;
use http_body_util::BodyExt;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use tektomancer_server::columnar;
use tektomancer_server::npc_dto as npc;
use tektomancer_server::npcs::dto::NpcPage;
use tektomancer_server::schema::SchemaIndex;
use tektomancer_server::sites::dto::{SiteDto, SiteLevel, SiteList};
use tektomancer_server::tactical::bake::{BakeAccepted, BakeRequest, BakeStatus};
use tektomancer_server::tactical::dto::{TacticalBlockDto, TacticalLayoutDto};
use tektomancer_server::tactical::dungeon_dto::DungeonDto;
use tektomancer_server::tactical::prefetch::{PrefetchAccepted, PrefetchRequest};
use tektomancer_server::tactical::rules_dto::RulesSidecarDto;
use tektomancer_server::tactical::scene_dto::SceneDto;
use tektomancer_server::{BlockError, ServerError};

#[test]
fn the_committed_files_are_served() {
    let dir = workspace().join("bindings/schema");
    let index = get(plain(), "/v1/schema");
    assert_eq!(index.header("content-type"), "application/json");
    assert_eq!(index.body, fs::read(dir.join("index.json")).unwrap());
    for schema in index.json()["schemas"].as_array().unwrap() {
        let served = get(plain(), schema["url"].as_str().unwrap());
        let headers = ["content-type", "cache-control"].map(|name| served.header(name));
        assert_eq!(headers, ["application/schema+json", "public, max-age=3600"]);
        let file = format!("{}.json", schema["name"].as_str().unwrap());
        assert_eq!(served.body, fs::read(dir.join(&file)).unwrap(), "{file}");
    }
    for name in ["Nope.json", "Npc", "..%2Fschema%2FNpc.json"] {
        let missing = ask(plain(), &format!("GET /v1/schema/{name}"));
        assert_eq!(missing.refusal(), (404, "not_found".into()), "{name}");
    }
}

/// Bodies by schema: where each is served, and the part of the reply it is.
const SERVED: &str = "
    Health /v1/health
    WorldInfo /v1/world
    CellSample /v1/cell/530/1063
    CellSample /v1/cell/894/1174
    PointSample /v1/point?x_m=0&y_m=0
    AreaRivers /v1/area/1/2/rivers
    AreaLakes /v1/area/1/2/lakes
    TacticalLayouts /v1/tactical/layouts
    TacticalLayoutDto /v1/tactical/layout/riverside
    TacticalLayoutDto /v1/tactical/layout/timber_house
    TacticalBlockDto /v1/tactical/cell/732/1081
    TacticalBlockDto /v1/tactical/window?gsx=33200&gsy=52656&w=32&h=32
    RulesSidecarDto /v1/tactical/cell/732/1081 /rules
    SceneDto /v1/tactical/cell/732/1081 /scene
    SceneDto /v1/tactical/dungeon/scene?seed=9
    TacticalScene /v1/tactical/cell/732/1081/scene
    TacticalLibraryDto /v1/tactical/library
    DungeonDto /v1/tactical/dungeon?seed=18446744073709551615
    DungeonDto /v1/tactical/dungeon?seed=7&kind=cave
    SiteList /v1/sites
    Site /v1/sites/16082272973977122710
    SiteLevel /v1/sites/16082272973977122710/levels/1
    Npc /v1/npc/46.24.5
    Sheet /v1/npc/12901117751307732419 /sheet
    NpcPage /v1/npcs?settlement=46&limit=200
    NpcDemo /v1/npc/demo
    Population /v1/npc/demo /population
    OccupationList /v1/npc/occupations
    SettlementList /v1/settlements?realm=1
    SettlementDetail /v1/settlements/1
    Settlement /v1/settlements/1 /record
    SettlementSociety /v1/settlements/1 /society
    TownPlan /v1/settlements/10/plan
    SettlementNpcs /v1/settlements/46/npcs
    RealmList /v1/realms
    RealmDetail /v1/realms/1
    RealmDetail /v1/realms/3
    Realm /v1/realms/2 /record
    RealmSociety /v1/realms/2 /politics
    Relation /v1/realms/2 /relations/0
    Event /v1/realms/2 /events/0
    Gazetteer /v1/gazetteer
    GazetteerFeature /v1/gazetteer?kind=sea /features/0
    GazetteerPoint /v1/gazetteer?kind=city /features/0
    SchemaIndex /v1/schema
";

fn served() -> impl Iterator<Item = (&'static str, Value)> {
    let rows = SERVED.lines().filter(|row| !row.is_empty());
    rows.map(|row| {
        let mut words = row.split_whitespace();
        let (name, uri) = (words.next().unwrap(), words.next().unwrap());
        let body = get(settled(), uri).json();
        let part = body.pointer(words.next().unwrap_or(""));
        (name, part.unwrap().clone())
    })
}

/// Bodies clients post, each accepted, and what came of it.
fn posted() -> Vec<(&'static str, Value)> {
    let server = settled();
    let accepted = |route: &str, body: &Value| {
        let reply = ask(server, &format!("POST /v1/{route} {body}"));
        assert!([200, 202].contains(&reply.status), "{route}");
        reply.json()
    };
    let demo = get(server, "/v1/npc/demo").json();
    let mut town = demo["settlement"].clone();
    town["tongue"] = json!({ "preset": "sylvan", "language_seed": u64::MAX.to_string(),
        "substrate_seed": "2", "dialect_seed": "3", "width": 1024, "height": 2048, "x": 10, "y": 20 });
    let mut population = json!({ "world_seed": "42", "settlement": town });
    population["buildings"] = demo["buildings"].clone();
    accepted("npc/population", &population);
    let person = json!({ "seed": "7", "job": "smith", "ancestry": "dwarf", "rank": "tradesfolk",
        "sex": "female", "tier": "village", "culture": "highland", "notable": true });
    accepted("npc/generate", &person);
    let prefetch = json!({ "gx": 1, "gy": 1, "radius": 1, "ppsq": 16, "demo_overlays": false });
    let warming = accepted("tactical/prefetch", &prefetch);
    let mut bake = json!({ "format_version": 1, "gx": 518, "gy": 822, "ppsq": 64 });
    let cell = get(server, "/v1/tactical/cell/518/822").json();
    (bake["world_grade"], bake["layout"]) = (json!(true), cell["layout"].clone());
    server.bake.hold(true);
    let baking = accepted("tactical/bake", &bake);
    let job = baking["status_url"].as_str().unwrap();
    let status = get(server, job).json();
    assert_eq!(ask(server, &format!("DELETE {job}")).status, 204);
    server.bake.hold(false);
    vec![
        ("PopulationRequest", population),
        ("GenerateNpcRequest", person),
        ("PrefetchRequest", prefetch),
        ("PrefetchAccepted", warming),
        ("BakeRequest", bake),
        ("BakeAccepted", baking),
        ("BakeStatus", status),
    ]
}

/// Bodies no request above is answered with.
fn made() -> Vec<(&'static str, Value)> {
    let area = settled().query.area_samples(1, 2).unwrap();
    let planned_source = String::from("tektomancer-refine");
    let not_yet = BlockError::NotYet { planned_source };
    let refused = |error: ServerError| {
        let body = runtime().block_on(error.into_response().into_body().collect());
        serde_json::from_slice(&body.unwrap().to_bytes()).unwrap()
    };
    vec![
        ("AreaCells", json!(columnar::build(&area[..900]).unwrap())),
        ("ApiError", refused(ServerError::Busy("queue".into()))),
        ("NotYetError", refused(ServerError::Block(not_yet))),
    ]
}

/// A body as the type that describes it writes it.
fn rewritten<T: DeserializeOwned + Serialize>(body: &Value) -> Value {
    let read: T = serde_json::from_value(body.clone()).unwrap();
    // Through text, where an `f32` keeps its shortest form.
    serde_json::from_str(&serde_json::to_string(&read).unwrap()).unwrap()
}

/// The types that only describe a body another crate's type writes.
fn mirror(name: &str) -> Option<fn(&Value) -> Value> {
    Some(match name {
        "TacticalLayoutDto" => rewritten::<TacticalLayoutDto>,
        "TacticalBlockDto" => rewritten::<TacticalBlockDto>,
        "RulesSidecarDto" => rewritten::<RulesSidecarDto>,
        "SceneDto" => rewritten::<SceneDto>,
        "DungeonDto" => rewritten::<DungeonDto>,
        "SiteList" => rewritten::<SiteList>,
        "Site" => rewritten::<SiteDto>,
        "SiteLevel" => rewritten::<SiteLevel>,
        "Npc" => rewritten::<npc::Npc>,
        "Sheet" => rewritten::<npc::Sheet>,
        "NpcPage" => rewritten::<NpcPage>,
        "NpcDemo" => rewritten::<npc::NpcDemo>,
        "Population" => rewritten::<npc::Population>,
        "PopulationRequest" => rewritten::<npc::PopulationRequest>,
        "GenerateNpcRequest" => rewritten::<npc::GenerateNpcRequest>,
        "OccupationList" => rewritten::<npc::OccupationList>,
        "PrefetchRequest" => rewritten::<PrefetchRequest>,
        "PrefetchAccepted" => rewritten::<PrefetchAccepted>,
        "BakeRequest" => rewritten::<BakeRequest>,
        "BakeAccepted" => rewritten::<BakeAccepted>,
        "BakeStatus" => rewritten::<BakeStatus>,
        "SchemaIndex" => rewritten::<SchemaIndex>,
        _ => return None,
    })
}

/// logic/16 invariant 3: every body fits its schema, and each type that
/// mirrors another crate's reads and writes it unchanged.
#[test]
fn every_body_fits_its_schema_and_mirror() {
    let mut names = BTreeSet::new();
    for (name, mut body) in served().chain(posted()).chain(made()) {
        names.insert(name);
        let schema = get(plain(), &format!("/v1/schema/{name}.json")).json();
        let validator = jsonschema::draft202012::new(&schema).unwrap();
        let errors: Vec<_> = validator.iter_errors(&body).take(5).collect();
        assert!(errors.is_empty(), "{name}: {errors:#?}");
        let Some(mirror) = mirror(name) else { continue };
        for rules in ["/rules", "/dungeon/rules"] {
            // `tektomancer-scene` leaves an empty list of edges out.
            if let Some(Value::Object(rules)) = body.pointer_mut(rules) {
                rules.entry("edges").or_insert(json!([]));
            }
        }
        assert!(mirror(&body) == body, "{name} is written differently");
    }
    let index = get(plain(), "/v1/schema").json();
    let published = index["schemas"].as_array().unwrap().iter();
    let published = published.map(|s| s["name"].as_str().unwrap());
    assert_eq!(names, published.collect());
}
