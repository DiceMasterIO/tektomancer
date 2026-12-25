//! From a generated world to a village served over HTTP: its map, its
//! buildings and the people in them.
use crate::{gate, society};
use axum::{body::Body, http::Request};
use http_body_util::BodyExt;
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::Arc;
use tektomancer_server::{router, AppState, ServerConfig};
use tokio::runtime::Runtime;
use tower::ServiceExt;

/// A freshly opened server, so everything it draws is cold.
struct Server(Arc<AppState>, Runtime);

impl Server {
    fn open() -> Self {
        let mut config = ServerConfig::new(society::settled().to_owned());
        config.library = society::world::workspace().join("assets/tactical/placeholder");
        Self(
            Arc::new(AppState::open(&config).unwrap()),
            Runtime::new().unwrap(),
        )
    }

    fn get(&self, uri: &str) -> Vec<u8> {
        let request = Request::get(uri).body(Body::empty()).unwrap();
        self.1.block_on(async {
            let reply = router(Arc::clone(&self.0)).oneshot(request).await.unwrap();
            assert_eq!(reply.status(), 200, "{uri}");
            reply
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .to_vec()
        })
    }

    fn json(&self, uri: &str) -> Value {
        serde_json::from_slice(&self.get(uri)).unwrap()
    }
}

/// The riverine village with the most people.
fn village(server: &Server) -> Value {
    let all = server.json("/v1/settlements?tier=village");
    let villages = all["settlements"].as_array().unwrap();
    let riverine = villages.iter().filter(|s| s["riverine"] == true);
    riverine
        .max_by_key(|s| s["population"].as_u64())
        .unwrap()
        .clone()
}

/// The village's own cell is built up by it, its map shows streets and house
/// walls, and everyone on the map lives or works in the building of the plan
/// they stand in.
#[test]
fn a_villages_people_stand_in_its_buildings() {
    let server = Server::open();
    let village = village(&server);
    let id = village["id"].as_str().unwrap();
    let at = format!("{}/{}", village["cell_x"], village["cell_y"]);
    let cell = server.json(&format!("/v1/cell/{at}"));
    assert_eq!(
        (&cell["built_by"], &cell["land_use"]),
        (&village["id"], &"built".into())
    );
    assert_eq!(cell["realm_id"], village["realm_id"]);
    let plan = server.json(&format!("/v1/settlements/{id}/plan"));
    let planned = plan["buildings"].as_array().unwrap();
    let planned: BTreeSet<_> = planned.iter().filter_map(|b| b["id"].as_str()).collect();
    let map = server.json(&format!("/v1/tactical/cell/{at}"));
    let squares = map["layout"]["squares"].as_array().unwrap();
    let streets = squares
        .iter()
        .filter(|s| s["ground"] == "dirt" || s["ground"] == "cobbles");
    let walls = map["layout"]["walls"].as_array().unwrap().len();
    assert!(planned.len() > 20 && streets.count() > 64 && walls > 20);
    let scene = server.json(&format!("/v1/tactical/cell/{at}/scene"));
    let tokens = scene["tokens"].as_array().unwrap();
    assert!(!tokens.is_empty());
    for token in tokens {
        let npc = server.json(&format!("/v1/npc/{}", token["npc_id"].as_str().unwrap()));
        let building = &token["building_id"];
        let there = &npc["home_building"] == building || &npc["workplace_building"] == building;
        assert!(
            there && planned.contains(building.as_str().unwrap()),
            "{token}"
        );
        assert_eq!(token["settlement_id"], village["id"]);
    }
}

/// A PNG's width and height, from its header.
fn size(png: &[u8]) -> [u32; 2] {
    [16, 20].map(|at| u32::from_be_bytes(png[at..at + 4].try_into().unwrap()))
}

/// The cell of Noreibor, a river village of 215 people that costs as much as
/// the one the budgets were set on. Most villages cost more (OI-80).
const CELL: (u64, u64) = (517, 958);

fn cold() -> Vec<Server> {
    (0..3).map(|_| Server::open()).collect()
}

/// A whole block as a PNG at 64 pixels a square (goal 50): its plan,
/// refinement, overlays, picture and encoding all cold.
#[test]
#[ignore = "release gate"]
fn gate_e2e_cold_block_png_64() {
    let (mut servers, (x, y)) = (cold(), CELL);
    let uri = format!("/v1/tactical/cell/{x}/{y}.png?ppsq=64");
    gate::gate("e2e_cold_block_png_64", 500, || {
        assert_eq!(size(&servers.pop().unwrap().get(&uri)), [4_096; 2]);
    });
}

/// A quarter of a block across the corner of four cells, on a server that has
/// drawn one of them.
#[test]
#[ignore = "release gate"]
fn gate_e2e_cold_quarter_window_64() {
    let (mut servers, (x, y)) = (cold(), CELL);
    let whole = format!("/v1/tactical/cell/{x}/{y}.png?ppsq=64");
    servers.iter().for_each(|server| drop(server.get(&whole)));
    let (x, y) = (x * 64 + 48, y * 64 + 48);
    let uri = format!("/v1/tactical/window.png?gsx={x}&gsy={y}&w=32&h=32&ppsq=64");
    gate::gate("e2e_cold_quarter_window_64", 250, || {
        assert_eq!(size(&servers.pop().unwrap().get(&uri)), [2_048; 2]);
    });
}
