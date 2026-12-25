//! Wall-clock budgets (logic/16 invariant 7), through the router.

use crate::gate::gate;
use crate::http::{config, get, plain, settle};
use crate::society;
use tektomancer_server::AppState;

/// Times requests a server has answered before.
fn warm(name: &str, budget_ms: u32, uris: &[&str]) {
    get(plain(), uris[0]);
    gate(name, budget_ms, || {
        assert_ne!(get(plain(), uris[0]).header("x-tektomancer-cache"), "miss");
    });
}

/// Times requests on servers of the settled world nobody has asked yet.
fn cold(name: &str, budget_ms: u32, uris: &[&str]) {
    let servers = [(); 3].map(|()| settle(|_| ()));
    let mut servers = servers.iter();
    gate(name, budget_ms, || {
        let server = servers.next().unwrap();
        uris.iter().for_each(|uri| drop(get(server, uri)));
    });
}

fn open(name: &str, budget_ms: u32, _: &[&str]) {
    let config = config(society::settled());
    gate(name, budget_ms, || AppState::open(&config).unwrap());
}

fn load(name: &str, budget_ms: u32, _: &[&str]) {
    let world = society::settled();
    gate(name, budget_ms, || tektomancer::World::load(world).unwrap());
}

/// Name, budget in milliseconds, what is timed.
macro_rules! gates {
    ($($name:ident $budget_ms:literal $time:ident $($uri:literal)*;)*) => {$(
        #[test]
        #[ignore = "release gate"]
        fn $name() {
            let name = stringify!($name).trim_start_matches("gate_");
            $time(name, $budget_ms, &[$($uri),*]);
        }
    )*};
}

gates! {
    gate_server_cached_layout_png 5 warm "/v1/tactical/layout/riverside.png";
    gate_server_cached_cell_tile 20 warm "/v1/tactical/cell/518/822/tiles/2/1/1.webp?ppsq=64";
    gate_server_warm_overview_tile 20 warm "/v1/tiles/overview/1/0/1.png";
    gate_server_cold_cell_json_scene 500 cold
        "/v1/tactical/cell/518/822" "/v1/tactical/cell/518/822/scene";
    gate_server_cold_window_128 1000 cold
        "/v1/tactical/window.png?gsx=33200&gsy=52656&w=32&h=32&ppsq=128";
    gate_server_area_cells_json 500 cold "/v1/area/1/2/cells";
    gate_server_area_cells_bin 250 cold "/v1/area/1/2/cells?format=bin";
    gate_server_open 2000 open;
    gate_world_load 100 load;
}
