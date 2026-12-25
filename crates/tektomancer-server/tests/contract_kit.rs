//! The Tektomancer side of the contract kit (`contract-kit/README.md`): every case
//! of `contract-kit/manifest.json`, replayed over the canonical world (MICRO,
//! seed 42, settled) with the default limits and the placeholder library.
//!
//! `TEKTOMANCER_BLESS_CONTRACT=1` rewrites what the cases expect, the fixture's
//! identity and `world.txt`. Cases are added and removed by hand.
#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

#[path = "it/http.rs"]
#[allow(dead_code)]
mod http;
#[path = "../../../tests/support/society.rs"]
mod society;

use http::{ask_with, get, Reply, Server};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fs, time::Duration};
use tektomancer_server::overview::OverviewLimits;
use tektomancer_server::AppState;

#[derive(Serialize, Deserialize)]
struct Manifest {
    kit_format: u32,
    about: String,
    fixture: Fixture,
    cases: Vec<Case>,
}

/// Which world, build and library the kit was recorded on.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Fixture {
    seed: Value,
    size: String,
    terrain: String,
    recipe_version: Value,
    society: bool,
    arda_version: Value,
    server_version: Value,
    world_json_blake3: String,
    world_fingerprint: String,
    library: Value,
    library_version: Value,
    contract_version: Value,
    api_version: Value,
    sheet_mapping: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Case {
    id: String,
    route: String,
    method: String,
    uri: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    request: Option<Posted>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    if_none_match_of: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    uri_from_location_of: Option<String>,
    status: u16,
    content_type: Option<String>,
    headers: BTreeMap<String, Option<String>>,
    schema: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    golden: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    body: Option<BodyHash>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Posted {
    content_type: String,
    body: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct BodyHash {
    sha256: String,
    bytes: usize,
}

fn kit(file: &str) -> PathBuf {
    society::world::workspace().join("contract-kit").join(file)
}

fn manifest() -> Manifest {
    serde_json::from_slice(&fs::read(kit("manifest.json")).unwrap()).unwrap()
}

/// Sends `case`; `before` holds the replies to the cases above it.
fn replay(server: &Server, case: &Case, before: &BTreeMap<String, Reply>) -> Reply {
    let (mut headers, mut body) = (Vec::new(), String::new());
    if let Some(of) = &case.if_none_match_of {
        headers.push(("if-none-match", before[of].header("etag")));
    }
    if let Some(posted) = &case.request {
        headers.push(("content-type", &*posted.content_type));
        body = fs::read_to_string(kit(&posted.body)).unwrap();
    }
    // Neighbours are listed as `queued` only while the queue is empty.
    assert!(server.prefetch.wait_idle(Duration::from_secs(600)));
    let line = format!("{} {} {body}", case.method, case.uri);
    ask_with(server, &line, &headers)
}

/// `case` expecting `reply`.
fn expecting(case: &Case, reply: &Reply) -> Case {
    let header = |name: &str| Some(reply.header(name).to_owned()).filter(|v| !v.is_empty());
    let sha256 = Sha256::digest(&reply.body);
    let hash = BodyHash {
        sha256: sha256.iter().map(|b| format!("{b:02x}")).collect(),
        bytes: reply.body.len(),
    };
    let headers = case.headers.keys().map(|k| (k.clone(), header(k)));
    Case {
        status: reply.status,
        content_type: header("content-type"),
        headers: headers.collect(),
        body: case.golden.is_none().then_some(hash),
        ..case.clone()
    }
}

/// The served world, and `<path>  <blake3>` of each of its files.
fn fixture(server: &Server) -> (Fixture, String) {
    let mut world = get(server, "/v1/world").json();
    let mut library = get(server, "/v1/tactical/library").json();
    let dir = society::settled();
    let hash = |file: &Path| blake3::hash(&fs::read(file).unwrap()).to_string();
    let files = society::world::files(dir).into_iter();
    let files = files.filter(|path| !path.ends_with(".fixture-stamp"));
    let line = |file: PathBuf| {
        let name = file.strip_prefix(dir).unwrap().to_string_lossy();
        format!("{}  {}\n", name.replace('\\', "/"), hash(&file))
    };
    let files: BTreeSet<String> = files.map(line).collect();
    let fixture = Fixture {
        seed: world["seed"].take(),
        size: "micro".into(),
        terrain: "fine".into(),
        recipe_version: world["fine_terrain"]["recipe_version"].take(),
        society: server.people.is_some(),
        arda_version: world["arda_version"].take(),
        server_version: world["server_version"].take(),
        world_json_blake3: hash(&dir.join("world.json")),
        world_fingerprint: "world.txt".into(),
        library: library["library"].take(),
        library_version: library["library_version"].take(),
        contract_version: world["contract_version"].take(),
        api_version: world["api_version"].take(),
        sheet_mapping: None,
    };
    (fixture, files.into_iter().collect())
}

/// Every case answers with its status, listed headers and exact bytes, and
/// JSON fits the schema the case names.
#[test]
fn every_case_replays() {
    let mut config = http::config(society::settled());
    config.overview = OverviewLimits::default();
    let server = Arc::new(AppState::open(&config).unwrap());
    // What it holds is admitted: library, society, shore index, largest plan.
    let r = server.resident;
    let held = [r.library, r.society, r.shore, r.plans].map(|bytes| bytes >> 20);
    assert_eq!(held, [89, 37, 4, 55]);
    assert!(server.admitted + r.total() <= server.ceiling);
    let blessing = std::env::var_os("TEKTOMANCER_BLESS_CONTRACT").is_some();
    let (mut kit_now, mut before, mut differ) = (manifest(), BTreeMap::new(), String::new());
    for case in &mut kit_now.cases {
        let recorded = case.clone();
        if let Some(of) = &case.uri_from_location_of {
            let of: &Reply = &before[of];
            case.uri = of.header("location").to_owned();
        }
        let reply = replay(&server, case, &before);
        *case = expecting(case, &reply);
        let mut same = *case == recorded;
        if let Some(golden) = case.golden.as_deref().map(kit) {
            if blessing {
                fs::write(&golden, &reply.body).unwrap();
            }
            same &= fs::read(&golden).is_ok_and(|bytes| bytes == reply.body);
        }
        if !same {
            differ += &format!("want {recorded:?}\n got {case:?}\n");
        }
        let json = reply.header("content-type").starts_with("application/json");
        if let Some(name) = case.schema.as_ref().filter(|_| json) {
            let schema = get(&server, &format!("/v1/schema/{name}.json")).json();
            let schema = jsonschema::draft202012::new(&schema).unwrap();
            assert!(schema.is_valid(&reply.json()), "{} is no {name}", case.id);
        }
        let earlier = before.insert(case.id.clone(), reply);
        assert!(earlier.is_none(), "{} twice", case.id);
    }
    let (fixture, files) = fixture(&server);
    if blessing {
        kit_now.fixture = fixture;
        let text = serde_json::to_string_pretty(&kit_now).unwrap() + "\n";
        fs::write(kit("manifest.json"), text).unwrap();
        fs::write(kit("world.txt"), files).unwrap();
        return;
    }
    let bless = "TEKTOMANCER_BLESS_CONTRACT=1 records an intended change";
    assert!(differ.is_empty(), "{bless}:\n{differ}");
    assert_eq!((kit_now.kit_format, kit_now.fixture), (1, fixture));
    assert_eq!(fs::read_to_string(kit("world.txt")).unwrap(), files);
}

/// The stable routes of the policy page, but for the tiles of a finished
/// bake, which exist only when a job in the background is done.
#[test]
fn every_stable_route_has_a_case() {
    let page = society::world::workspace().join("docs/capstone/versioning.md");
    let page = fs::read_to_string(page).unwrap();
    let rows = page.lines().filter_map(|l| l.strip_prefix("| `"));
    let rows = rows.filter_map(|l| l.split_once("` | stable |"));
    let mut stable: BTreeSet<_> = rows.map(|(route, _)| route.to_owned()).collect();
    assert!(stable.remove("GET /v1/tactical/bake/{id}/tiles/{z}/{x}/{y}.webp"));
    let covered: BTreeSet<String> = manifest().cases.into_iter().map(|c| c.route).collect();
    assert_eq!(covered, stable);
}
