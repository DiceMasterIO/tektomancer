//! Background work: baking edited cells and warming neighbours.

use crate::golden;
use crate::http::{ask, ask_with, fresh, get, plain, Reply, Server};
use serde_json::{json, Value};
use std::time::Duration;
use tektomancer_server::tactical::bake::{BakeState, QUEUE_JOBS};
use tektomancer_server::tactical::block::BlockRequest;

const CELL: &str = "/v1/tactical/cell/518/822";
const BAKE: &str = "/v1/tactical/bake";
const LONG: Duration = Duration::from_secs(300);

/// The cell's layout, as an editor gets it.
fn layout() -> Value {
    get(plain(), CELL).json()["layout"].take()
}

/// Posts the cell with `layout` in it, at 64 pixels a square and graded.
fn post(server: &Server, layout: &Value) -> Reply {
    let mut body = json!({ "gx": 518, "gy": 822, "ppsq": 64, "world_grade": true });
    body["layout"] = layout.clone();
    ask(server, &format!("POST {BAKE} {body}"))
}

/// The address of the job a post was accepted as.
fn accepted(reply: &Reply) -> String {
    let (job, url) = (reply.json(), reply.header("location"));
    assert_eq!((reply.status, &job["status_url"]), (202, &json!(url)));
    url.to_owned()
}

fn gone(reply: &Reply) -> bool {
    reply.refusal() == (404, "not_found".into())
}

/// logic/16 §api-tactical: a bake draws the world but where the cell was
/// edited, and fills no shared cache.
#[test]
fn a_bake_is_the_cell_with_its_edit() {
    let server = fresh(|c| c.prefetch_workers = 0);
    let mut layout = layout();
    // A paved square in the middle of tile 3/5/5, and a barrel outside the cell.
    layout["squares"][44 * 64 + 44]["ground"] = json!("cobbles");
    let barrel = json!({ "asset": { "id": "prop.barrel" }, "x": 70.5, "y": 3.5 });
    layout["placements"].as_array_mut().unwrap().push(barrel);
    let job = accepted(&post(&server, &layout));
    assert!(server.bake.wait_idle(LONG));
    assert_eq!(server.tactical.cache_counts(), [0; 4]);
    let status = get(&server, &job);
    let baked = |z, x, y| get(&server, &format!("{job}/tiles/{z}/{x}/{y}.webp")).body;
    let level = |z: usize| {
        let tiles = (0..1 << (2 * z)).map(|i| baked(z, i % (1 << z), i >> z));
        (format!("level {z}"), tiles.collect::<Vec<_>>().concat())
    };
    let levels = [0, 1, 2, 3].map(level);
    let bytes: usize = levels.iter().map(|(_, tiles)| tiles.len()).sum();
    golden::check("bake", levels);
    // The south-east of the cell as a window, nine tiles large.
    for (x, y, edited) in [(5, 5, true), (7, 5, false), (5, 7, false), (7, 7, false)] {
        let tile = format!("/v1/tactical/window/tiles/2/{}/{}.webp", x - 5, y - 5);
        let part = "gsx=33192&gsy=52648&w=24&h=24&ppsq=64&world_grade=1";
        let drawn = get(&server, &format!("{tile}?{part}")).body;
        assert_eq!(baked(3, x, y) != drawn, edited, "{x},{y}");
    }
    let expected = json!({
        "format_version": 1, "job_id": job.strip_prefix("/v1/tactical/bake/"), "state": "done",
        "gx": 518, "gy": 822, "origin_gs": [518 * 64, 822 * 64], "world_grade": true,
        "tiles": { "tile_px": 512, "ppsq": 64, "image_width_px": 4096,
            "image_height_px": 4096, "max_zoom": 3, "format": "webp" },
        "tile_count": 85, "total_bytes": bytes, "error": null,
        "generator_version": env!("CARGO_PKG_VERSION"),
        "ignored": { "walls": 0, "placements": 1, "lights": 0 },
    });
    assert_eq!(status.json(), expected);
    let again = post(&server, &layout);
    assert_eq!((again.status, again.header("location")), (200, &*job));
    for tile in ["4/0/0", "3/8/0", "3/0/8"] {
        let missing = ask(&server, &format!("GET {job}/tiles/{tile}.webp"));
        assert!(gone(&missing), "{tile}");
    }
    let tile = format!("GET {job}/tiles/0/0/0.webp");
    let known = ask(&server, &tile);
    let keep = [&status, &known].map(|r| r.header("cache-control"));
    assert_eq!(keep, ["no-store"; 2]);
    let known = [("if-none-match", known.header("etag"))];
    assert_eq!(ask_with(&server, &tile, &known).status, 304);
}

/// Jobs are named by their content, wait in a short queue, are forgotten
/// when deleted, and keep no request waiting.
#[test]
fn bakes_wait_in_a_bounded_queue() {
    let server = fresh(|c| c.prefetch_workers = 0);
    let mut layout = layout();
    let mut raised = |feet: usize| {
        layout["squares"][0]["elevation_ft"] = json!(feet);
        post(&server, &layout)
    };
    server.bake.hold(true);
    let mut jobs = vec![accepted(&raised(999))];
    let id = jobs[0].rsplit('/').next().unwrap();
    assert!(server.bake.wait_state(id, BakeState::Running, LONG));
    let state = |job: &str| get(&server, job).json()["state"].take();
    for feet in 1_000..1_000 + QUEUE_JOBS {
        let [job, same] = [(); 2].map(|()| accepted(&raised(feet)));
        assert_eq!((&same, state(&job)), (&job, json!("queued")));
        jobs.push(job);
    }
    assert_eq!(raised(2_000).refusal(), (503, "busy".into()));
    // The cell is drawn while the bake holds its lane.
    get(&server, &format!("{CELL}.png?ppsq=16"));
    assert_eq!(state(&jobs[0]), "running");
    let unfinished = format!("GET {}/tiles/0/0/0.webp", jobs[0]);
    assert!(gone(&ask(&server, &unfinished)));
    for job in &jobs {
        let delete = format!("DELETE {job}");
        assert_eq!(ask(&server, &delete).status, 204);
        assert!(gone(&ask(&server, &delete)));
    }
    server.bake.hold(false);
    assert!(server.bake.wait_idle(LONG));
    let forgotten = |job: &String| gone(&ask(&server, &format!("GET {job}")));
    assert!(jobs.iter().all(forgotten));
}

fn prefetch(server: &Server, body: &Value) -> Reply {
    ask(server, &format!("POST /v1/tactical/prefetch {body}"))
}

#[test]
fn both_lanes_can_be_switched_off() {
    let server = fresh(|c| (c.bake_workers, c.prefetch_workers) = (0, 0));
    let baked = post(&server, &layout());
    assert_eq!(baked.refusal(), (501, "not_implemented".into()));
    let reply = prefetch(&server, &json!({ "gx": 1, "gy": 0 })).json();
    let cells = reply["cells"].as_array().unwrap();
    assert!(cells.len() == 5 && cells.iter().all(|c| c["status"] == "dropped"));
    assert_eq!(reply["queue_len"], 0);
}

/// logic/16 §api-prefetch: the neighbours' bodies and images are warm and
/// the same, the open cell's are left to its request.
#[test]
fn prefetching_warms_the_neighbours() {
    let server = fresh(|_| ());
    let accepted = prefetch(&server, &json!({ "gx": 518, "gy": 822, "ppsq": 16 }));
    assert_eq!(accepted.status, 202);
    let around = (821..824).flat_map(|gy| (517..520).map(move |gx| (gx, gy)));
    let around: Vec<_> = around.filter(|at| *at != (518, 822)).collect();
    let cell = |(gx, gy)| json!({ "gx": gx, "gy": gy, "status": "queued", "image": true });
    let listed: Vec<_> = around.iter().copied().map(cell).collect();
    assert_eq!(accepted.json()["cells"], json!(listed));
    assert!(server.prefetch.wait_idle(LONG));
    let warm = |(gx, gy)| {
        let (cell, world) = (BlockRequest::cell(gx, gy), (1024 * 64, 2048 * 64));
        server.tactical.image_warm(&cell, world, 16).unwrap()
    };
    assert!(around.into_iter().all(warm) && !warm((518, 822)));
    let body = "/v1/tactical/cell/519/822?ppsq=16";
    assert_eq!(get(&server, body).header("x-tektomancer-cache"), "hit");
    let tile = "/v1/tactical/cell/519/822/tiles/1/1/0.webp?ppsq=16";
    for uri in [body, tile] {
        assert!(get(&server, uri).body == get(plain(), uri).body, "{uri}");
    }
}

/// Neighbours are clipped to the world, and their images to what the caches
/// hold: at 128 pixels a square, one.
#[test]
fn prefetching_is_bounded() {
    let listed = |body| {
        let reply = prefetch(plain(), &body).json();
        let cells = reply["cells"].as_array().unwrap().clone();
        let drawn = cells.iter().filter(|c| c["image"] == true).count();
        (cells.len(), drawn)
    };
    let west = json!({ "gx": 0, "gy": 0, "radius": 2, "ppsq": 128, "demo_overlays": true });
    let east = json!({ "gx": 1023, "gy": 2047, "radius": 1, "ppsq": 32 });
    assert_eq!((listed(west), listed(east)), ((8, 1), (3, 3)));
}

/// A job that panics fails alone; its worker takes the next one.
#[test]
fn workers_survive_panicking_jobs() {
    let server = fresh(|c| c.prefetch_workers = 1);
    // The coast: one of the eight neighbours is land.
    let coast = json!({ "gx": 528, "gy": 661, "ppsq": 16 });
    let mut layout = layout();
    let breaking = |fault| {
        server.bake.inject_panic(fault);
        server.prefetch.inject_panic(fault);
    };
    breaking(true);
    let job = accepted(&post(&server, &layout));
    assert_eq!(prefetch(&server, &coast).status, 202);
    assert!(server.bake.wait_idle(LONG) && server.prefetch.wait_idle(LONG));
    let failed = get(&server, &job).json();
    let outcome = json!([failed["state"], failed["error"]["code"]]);
    assert_eq!(outcome, json!(["failed", "internal"]));
    assert_eq!(post(&server, &layout).status, 200);
    breaking(false);
    server.bake.hold(true);
    layout["squares"][0]["elevation_ft"] = json!(1_000);
    let next = accepted(&post(&server, &layout));
    let id = next.rsplit('/').next().unwrap();
    assert!(server.bake.wait_state(id, BakeState::Running, LONG));
    assert_eq!(ask(&server, &format!("DELETE {next}")).status, 204);
    server.bake.hold(false);
    let retried = prefetch(&server, &coast).json();
    assert_eq!(retried["cells"][4]["status"], "queued");
    assert!(server.prefetch.wait_idle(LONG));
    let warm = get(&server, "/v1/tactical/cell/529/661?ppsq=16");
    assert_eq!(warm.header("x-tektomancer-cache"), "hit");
}
