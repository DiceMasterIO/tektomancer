//! The served worlds, and requests to them.

use crate::society;
use axum::body::Body;
use axum::http::{HeaderMap, Request};
use http_body_util::BodyExt;
use serde_json::Value;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use tektomancer_blocks::sites::{Entrance, SiteOverlays};
use tektomancer_blocks::society::SocietyOverlays;
use tektomancer_dungeon::Kind;
use tektomancer_midzoom::Landscape;
use tektomancer_server::admission::PipelineLimits;
use tektomancer_server::etag::{world_identity, Etags};
use tektomancer_server::relief::{Relief, ReliefLimits};
use tektomancer_server::sites::Sites;
use tektomancer_server::tactical::refine_blocks::RefineBlocks;
use tektomancer_server::{router, AppState, QueryLimits, ServerConfig, WorldQuery};
use tokio::runtime::{Builder, Runtime};
use tower::ServiceExt;

pub type Server = Arc<AppState>;

/// The defaults over `world` with the committed library, and an overview
/// pyramid of two levels, which draws in a fraction of a second.
pub fn config(world: &Path) -> ServerConfig {
    let mut config = ServerConfig::new(world.to_owned());
    config.library = society::world::workspace().join(&config.library);
    config.overview.tile_base_px = 512;
    config
}

/// The world as `tektomancer generate` leaves it, for every test that only asks.
pub fn plain() -> &'static Server {
    static SERVER: OnceLock<Server> = OnceLock::new();
    SERVER.get_or_init(|| fresh(|_| ()))
}

/// The settled world, likewise.
pub fn settled() -> &'static Server {
    static SERVER: OnceLock<Server> = OnceLock::new();
    SERVER.get_or_init(|| settle(|_| ()))
}

/// A server of its own, with cold caches, over the plain world.
pub fn fresh(edit: impl FnOnce(&mut ServerConfig)) -> Server {
    let mut config = config(society::world::plain());
    edit(&mut config);
    Arc::new(AppState::open(&config).unwrap())
}

/// The settled world, wired as `AppState::open` does it. That also draws the
/// plans of all towns, half a minute which every test run alone would wait
/// for; `contract_kit.rs` does it once.
pub fn settle(edit: impl FnOnce(&mut ServerConfig)) -> Server {
    let dir = society::settled();
    let mut server = Arc::into_inner(fresh(edit)).unwrap();
    let query = WorldQuery::open(dir, QueryLimits::default()).unwrap();
    let people = Arc::new(tektomancer_people::World::open(dir).unwrap());
    let settlements = &people.files.settlements.settlements;
    let sites = Sites::place(&query, Some(settlements), server.tactical.library()).unwrap();
    let layers = Arc::new(SocietyOverlays::open(Arc::clone(&people)).unwrap());

    let (world, zoom) = (query.shared_world(), server.overview.pyramid().max_zoom);
    let land = Some(Landscape::new(Arc::clone(&layers)));
    let relief = Relief::open_with(world, zoom, ReliefLimits::default(), land).unwrap();
    let names = people.files.gazetteer.as_ref().unwrap();
    server
        .overview
        .set_labels(relief.enable_labels(names, settlements).unwrap());

    let entrances = sites.all().iter().map(|site| {
        let ([gsx, gsy], cave) = (site.entrance_gs(), site.kind == Kind::Cave);
        Entrance { gsx, gsy, cave }
    });
    let layers = Arc::new(SiteOverlays::new(Some(layers), entrances.collect()));
    let blocks = RefineBlocks::new(people.src.clone(), layers, &PipelineLimits::default());
    let (tactical, identity) = (&mut server.tactical, world_identity(dir).unwrap());
    tactical.set_etags(Etags::new(&identity, 42, tactical.library_version()));
    tactical.set_tint_source(relief.shared_world().unwrap());
    tactical.set_block_source(Box::new(blocks));
    (server.query, server.sites, server.relief) = (query, sites, relief);
    server.people = Some(people);
    Arc::new(server)
}

pub struct Reply {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", |v| v.to_str().unwrap())
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }

    /// The status and `error.code` of a refusal.
    pub fn refusal(&self) -> (u16, String) {
        let code = self.json()["error"]["code"].as_str().unwrap().to_owned();
        (self.status, code)
    }
}

pub fn runtime() -> &'static Runtime {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        let mut threads = Builder::new_multi_thread();
        threads.worker_threads(4).enable_all().build().unwrap()
    })
}

/// The request a line `METHOD URI [JSON body]` writes.
pub fn request(line: &str) -> Request<Body> {
    let mut parts = line.splitn(3, ' ').map(str::to_owned);
    let (method, uri) = (parts.next().unwrap(), parts.next().unwrap());
    let mut request = Request::builder().method(&*method).uri(uri);
    let body = parts.next().unwrap_or_default();
    if !body.is_empty() {
        request = request.header("content-type", "application/json");
    }
    request.body(Body::from(body)).unwrap()
}

pub async fn send(server: Server, request: Request<Body>) -> Reply {
    let (head, body) = router(server).oneshot(request).await.unwrap().into_parts();
    Reply {
        status: head.status.as_u16(),
        headers: head.headers,
        body: body.collect().await.unwrap().to_bytes().to_vec(),
    }
}

/// The reply to one request line with headers of its own.
pub fn ask_with(server: &Server, line: &str, headers: &[(&'static str, &str)]) -> Reply {
    let mut request = request(line);
    for (name, value) in headers {
        request.headers_mut().insert(*name, value.parse().unwrap());
    }
    runtime().block_on(send(Arc::clone(server), request))
}

pub fn ask(server: &Server, line: &str) -> Reply {
    ask_with(server, line, &[])
}

/// The reply of `GET uri`, which must be a success.
pub fn get(server: &Server, uri: &str) -> Reply {
    let reply = ask(server, &format!("GET {uri}"));
    let start = String::from_utf8_lossy(&reply.body[..reply.body.len().min(200)]);
    assert_eq!(reply.status, 200, "{uri}: {start}");
    reply
}
