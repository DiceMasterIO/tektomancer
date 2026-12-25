//! What single requests cannot show: caches, queues, abandoned requests,
//! revalidation, other origins and bodies that are too much.

use crate::http::{ask, ask_with, fresh, get, plain, request, runtime, send, Reply, Server};
use crate::society;
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tektomancer_server::npc::{MAX_BODY_BYTES, MAX_GENERATE_BODY_BYTES};
use tektomancer_server::npcs::page::{page, Filter, DEFAULT_LIMIT};
use tektomancer_server::tactical::block::{Block, BlockRequest, PendingBlocks};
use tektomancer_server::{BlockError, BlockSource};
use tektomancer_tactical::Library;
use tokio::task::JoinHandle;

fn start(server: &Server, uri: &str) -> JoinHandle<Reply> {
    runtime().spawn(send(Arc::clone(server), request(&format!("GET {uri}"))))
}

/// Waits until `n` requests wait for the lane or for each other.
fn until_parked(server: &Server, n: usize) {
    let end = Instant::now() + Duration::from_secs(60);
    while server.tactical.parked() != n {
        assert!(Instant::now() < end, "{} parked", server.tactical.parked());
        std::thread::yield_now();
    }
}

/// logic/16 §api-cache: one render and one pyramid, which then holds the
/// render for the PNG too.
#[test]
fn requests_for_one_map_share_its_render() {
    let server = fresh(|c| c.prefetch_workers = 0);
    server.tactical.hold_request_lane(true);
    let tile = |i| {
        let (x, y) = (i % 2, i / 2 % 2);
        format!("/v1/tactical/cell/529/812/tiles/1/{x}/{y}.webp?ppsq=16")
    };
    let waiting: Vec<_> = (0..16).map(|i| start(&server, &tile(i))).collect();
    until_parked(&server, 16);
    server.tactical.hold_request_lane(false);
    for (i, reply) in waiting.into_iter().enumerate() {
        let reply = runtime().block_on(reply).unwrap();
        assert_eq!(
            (reply.status, reply.header("x-tektomancer-cache")),
            (200, "miss")
        );
        assert!(reply.header("server-timing").starts_with("tactical;dur="));
        let again = get(&server, &tile(i));
        assert!(again.header("x-tektomancer-cache") == "hit" && again.body == reply.body);
    }
    assert_eq!(server.tactical.cache_counts(), [0, 1, 0, 4]);
    get(&server, "/v1/tactical/cell/529/812.png?ppsq=16");
    assert_eq!(server.tactical.build_counts(), [1, 1]);
}

#[test]
fn an_abandoned_request_leaves_the_queue() {
    let server = fresh(|c| c.prefetch_workers = 0);
    server.tactical.hold_request_lane(true);
    let tile = |gx| format!("/v1/tactical/cell/{gx}/812/tiles/0/0/0.webp?ppsq=16");
    let gone = start(&server, &tile(529));
    until_parked(&server, 1);
    gone.abort();
    until_parked(&server, 0);
    let live = start(&server, &tile(530));
    until_parked(&server, 1);
    server.tactical.hold_request_lane(false);
    assert_eq!(runtime().block_on(live).unwrap().status, 200);
    assert_eq!(server.tactical.build_counts(), [1, 1]);
    assert_eq!(get(&server, &tile(529)).body, get(plain(), &tile(529)).body);
}

/// logic/16 §api-cache: a tag names the request, so a cold server knows it.
#[test]
fn a_known_tag_is_answered_without_work() {
    let cold = fresh(|_| ());
    let ask = |server, uri: &str, tags: &str| {
        let reply = ask_with(server, &format!("GET {uri}"), &[("if-none-match", tags)]);
        assert!((reply.status == 304) == reply.body.is_empty(), "{uri}");
        (reply.status, reply.header("etag").to_owned())
    };
    let cell = "/v1/tactical/cell/529/812";
    let window = "gx0=529&gy0=812&w=1&h=1&ppsq=16";
    let site = format!("/v1/sites/{}", plain().sites.all()[0].id);
    for uri in [
        "/v1/overview.png?quality=512&style=classic",
        "/v1/tiles/relief/9/119/311.webp",
        &format!("{cell}?ppsq=16"),
        &format!("{cell}.png?ppsq=16"),
        &format!("{cell}/tiles/0/0/0.webp?ppsq=16"),
        &format!("{cell}/scene?time=night"),
        &format!("/v1/tactical/window?{window}"),
        &format!("/v1/tactical/window.png?{window}"),
        &format!("/v1/tactical/window/tiles/0/0/0.webp?{window}"),
        "/v1/tactical/dungeon?seed=7&w=16&h=16",
        "/v1/tactical/dungeon.png?seed=7&w=16&h=16&ppsq=64",
        "/v1/tactical/dungeon/scene?seed=7&w=16&h=16",
        "/v1/tactical/layout/riverside",
        "/v1/tactical/layout/riverside.png?ppsq=64",
        "/v1/tactical/layout/riverside/tiles/0/0/0.webp?ppsq=64",
        "/v1/tactical/library/asset/effect.web.0.png",
        "/v1/sites",
        &site,
        &format!("{site}/levels/1"),
        &format!("{site}/levels/1.png?ppsq=64"),
        &format!("{site}/levels/1/scene"),
    ] {
        let (status, tag) = ask(plain(), uri, "\"other\"");
        assert_eq!(status, 200, "{uri}");
        for known in [&tag, &format!("\"other\", {tag}"), "*"] {
            assert_eq!(ask(&cold, uri, known), (304, tag.clone()), "{uri}");
        }
    }
    let tile = "/v1/tiles/overview/0/0/0.webp";
    assert_eq!(ask(&cold, tile, "*").0, 304);
    let work = (cold.tactical.build_counts(), cold.tactical.cache_counts());
    assert_eq!(work, ([0; 2], [0; 4]));
}

/// Pages of other sites may not read a local server.
#[test]
fn only_local_origins_are_allowed() {
    let ask = |method: &str, origin| {
        let headers = [
            ("origin", origin),
            ("access-control-request-method", "POST"),
        ];
        ask_with(plain(), &format!("{method} /v1/tactical/render"), &headers)
    };
    let local = "http://localhost:5173 http://127.0.0.1:3000 https://localhost http://[::1]:8080";
    for origin in local.split(' ') {
        let reply = ask("OPTIONS", origin);
        let allowed = |what| reply.header(&format!("access-control-allow-{what}"));
        assert_eq!(allowed("origin"), origin);
        assert_eq!(allowed("methods"), "GET,HEAD,POST,DELETE,OPTIONS");
        assert_eq!(allowed("headers"), "content-type,if-none-match");
    }
    let other = "https://example.com http://localhost.evil.com http://127.0.0.1.nip.io:80 \
        file://localhost http://localhost: http://localhost:80x http://[::1]8080";
    for origin in other.split_whitespace() {
        let reply = ask("OPTIONS", origin);
        assert_eq!(reply.header("access-control-allow-origin"), "", "{origin}");
    }
    let exposed = "etag,x-tektomancer-cache,location,x-tektomancer-sheet-mapping";
    let reply = ask("GET", "http://localhost");
    assert_eq!(reply.header("access-control-expose-headers"), exposed);
}

/// Each area body is about 100 MB of samples, and admission counts
/// `area_builds` of them.
#[test]
fn area_bodies_wait_for_a_build_slot() {
    let server = fresh(|_| ());
    let all = runtime()
        .block_on(server.area_builds.acquire_many(2))
        .unwrap();
    assert_eq!(server.area_builds.available_permits(), 0);
    let mut waiting = start(&server, "/v1/area/0/0/cells?format=bin");
    let mut wait = |ms| {
        let limit = Duration::from_millis(ms);
        runtime().block_on(async { tokio::time::timeout(limit, &mut waiting).await })
    };
    assert!(wait(200).is_err(), "built without a slot");
    drop(all);
    assert_eq!(wait(60_000).unwrap().unwrap().status, 200);
}

/// A JSON content type forces a preflight, so other sites cannot post.
#[test]
fn posted_bodies_are_json_within_their_limit() {
    let render = plain().tactical.limits().max_body_bytes;
    for (route, limit, over, other) in [
        ("npc/generate", MAX_GENERATE_BODY_BYTES, 413, 415),
        ("npc/population", MAX_BODY_BYTES, 413, 400),
        ("tactical/render", render, 413, 415),
        ("tactical/bake", render, 413, 415),
        ("tactical/prefetch", 2 << 20, 400, 415),
    ] {
        let post = |bytes: usize, kind| {
            let line = format!("POST /v1/{route} {{{}}}", " ".repeat(bytes - 2));
            ask_with(plain(), &line, &[("content-type", kind)]).status
        };
        let json = "application/json; charset=utf-8";
        assert_ne!(post(limit, json), 413, "{route}");
        assert_eq!(post(limit + 1, json), over, "{route}");
        assert_eq!(post(2, "text/plain"), other, "{route}");
    }
}

/// Blocks that are not there yet in the west, and break in the east.
#[derive(Debug)]
struct Faulty;

impl BlockSource for Faulty {
    fn block(&self, req: &BlockRequest, library: &Library) -> Result<Block, BlockError> {
        assert!(req.gsx0 < 512 * 64, "a fault in the source");
        PendingBlocks.block(req, library)
    }
}

/// A panic in a handler answers 500 and leaves the server working.
#[test]
fn a_failing_block_source_fails_one_request() {
    let state = Arc::into_inner(fresh(|_| ())).unwrap();
    let server = Arc::new(state.with_block_source(Box::new(Faulty)));
    for _ in 0..2 {
        let broken = ask(&server, "GET /v1/tactical/cell/600/600");
        assert_eq!(broken.refusal(), (500, "internal".into()));
        let pending = ask(&server, "GET /v1/tactical/cell/1/1");
        assert_eq!(pending.refusal(), (501, "not_implemented".into()));
        assert_eq!(pending.json()["planned_source"], "tektomancer-refine");
    }
}

#[test]
fn pages_reuse_a_settlements_skeleton() {
    let people = tektomancer_people::World::open(society::settled()).unwrap();
    let everyone = Filter {
        settlement: Some(638),
        building: None,
        job: None,
        realm: None,
        notable: None,
        limit: DEFAULT_LIMIT,
        cursor: None,
    };
    let pages = [(); 2].map(|()| json!(page(&people, &everyone).unwrap()));
    assert_eq!((people.skeletons_built(), &pages[0]), (1, &pages[1]));
}
