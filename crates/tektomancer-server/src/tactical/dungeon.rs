//! `GET /v1/tactical/dungeon`, `/dungeon.png` and `/dungeon/scene`: dungeon
//! and cave battle maps from `tektomancer-dungeon`.
//!
//! The level is chosen by `?seed=N`, or by `?gx=&gy=` (a world cell), whose
//! seed is `tektomancer_dungeon::site_seed(world seed, gx, gy, kind)`, so a world's
//! site always opens onto the same level. `kind` is `dungeon` (default) or
//! `cave`; `w` and `h` are the size in squares (default 48 × 36, each
//! 16–160). Images and scenes are drawn with the served library and world
//! seed, like every other tactical image.

use super::routes::{image_options, log, Reply};
use super::world_routes::cell_of;
use super::{Anchor, Hit};
use crate::error::{ServerError, ServerResult};
use crate::routes::{blocking, params, parse, value, Params};
use crate::AppState;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use axum::Json;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;
use tektomancer_dungeon::{generate, site_seed, Dungeon, Kind};
use tektomancer_scene::Scene;
use tektomancer_tactical::{Library, TacticalLayout};

type Shared = State<Arc<AppState>>;

/// Default size in squares.
pub const DEFAULT_SIZE: (u32, u32) = (48, 36);

/// The generation parameters a query names.
fn level(
    state: &AppState,
    q: &BTreeMap<String, String>,
) -> ServerResult<tektomancer_dungeon::Params> {
    let kind = match q.get("kind") {
        None => Kind::Dungeon,
        Some(k) => Kind::parse(k).map_err(|e| ServerError::BadRequest(e.to_string()))?,
    };
    let width = value(q, "w")?.unwrap_or(DEFAULT_SIZE.0);
    let height = value(q, "h")?.unwrap_or(DEFAULT_SIZE.1);
    let seed = match (q.get("seed"), q.get("gx"), q.get("gy")) {
        (Some(s), None, None) => parse::<u64>("seed", s)?,
        (None, Some(gx), Some(gy)) => {
            let (gx, gy) = cell_of(state, gx, gy)?;
            let salt = match kind {
                Kind::Dungeon => 0,
                Kind::Cave => 1,
            };
            site_seed(
                state.tactical.world_seed(),
                i64::from(gx),
                i64::from(gy),
                salt,
            )
        }
        _ => {
            return Err(ServerError::BadRequest(
                "give either seed, or gx and gy (a world cell)".into(),
            ))
        }
    };
    let p = tektomancer_dungeon::Params {
        seed,
        kind,
        width,
        height,
    };
    p.check()
        .map_err(|e| ServerError::BadRequest(e.to_string()))?;
    Ok(p)
}

fn build(state: &AppState, q: &BTreeMap<String, String>) -> ServerResult<Dungeon> {
    let p = level(state, q)?;
    generate(&p).map_err(|e| ServerError::Internal(e.to_string()))
}

/// The scene of a level, drawn with the seed its image is drawn with
/// (review 3.6-4).
pub(crate) fn scene_of(world_seed: u64, library: &Library, d: &Dungeon) -> ServerResult<Scene> {
    let seed = super::key::render_seed(world_seed, &Anchor::Name(d.layout.name.clone()));
    tektomancer_scene::build_scene(&d.layout, library, seed, Some(&d.rules))
        .map_err(|e| ServerError::Internal(format!("scene: {e}")))
}

/// Paints the level `layout` gives, anchored to its name, and replies with
/// the PNG; the request is logged as `route`.
pub(crate) async fn paint(
    state: Arc<AppState>,
    reply: Reply,
    route: &str,
    (ppsq, grid): (u32, bool),
    layout: impl FnOnce(&AppState) -> ServerResult<TacticalLayout> + Send + 'static,
) -> ServerResult<Response> {
    let (name, out) = blocking(state, move |s| {
        let layout = layout(s)?;
        let t = &s.tactical;
        t.admit(&layout, ppsq)?;
        let key = t.key(&layout, Anchor::Name(layout.name.clone()), ppsq, grid)?;
        let out = t.png(&layout, &key)?;
        Ok((layout.name, out))
    })
    .await?;
    let detail = format!("{name} ppsq={ppsq} grid={}", u8::from(grid));
    Ok(reply.encoded(route, &detail, out, "image/png"))
}

/// `GET /dungeon`: the level, its rules sidecar and its description.
pub(super) async fn dungeon(
    State(state): Shared,
    headers: HeaderMap,
    query: Params,
) -> ServerResult<Response> {
    let start = Instant::now();
    let q = params(query)?;
    let reply = Reply::of_request(&state, start, "dungeon", &[], &q);
    if let Some(r) = reply.not_modified(&headers) {
        return Ok(r);
    }
    let d = blocking(state, move |s| build(s, &q)).await?;
    log("dungeon", &d.layout.name, Hit::Miss, 0, start);
    Ok(reply.body(Json(d)))
}

/// `GET /dungeon/scene`: the `tektomancer-scene` scene of the level.
pub(super) async fn dungeon_scene(
    State(state): Shared,
    headers: HeaderMap,
    query: Params,
) -> ServerResult<Response> {
    let start = Instant::now();
    let q = params(query)?;
    let reply = Reply::of_request(&state, start, "dungeon.scene", &[], &q);
    if let Some(r) = reply.not_modified(&headers) {
        return Ok(r);
    }
    let scene = blocking(state, move |s| {
        let t = &s.tactical;
        scene_of(t.world_seed(), t.library(), &build(s, &q)?)
    })
    .await?;
    log("dungeon_scene", &scene.name, Hit::Miss, 0, start);
    Ok(reply.body(Json(scene)))
}

/// `GET /dungeon.png?ppsq=&grid=`: the painted level.
pub(super) async fn dungeon_png(
    State(state): Shared,
    headers: HeaderMap,
    query: Params,
) -> ServerResult<Response> {
    let start = Instant::now();
    let q = params(query)?;
    let reply = Reply::of_request(&state, start, "dungeon.png", &[], &q);
    if let Some(r) = reply.not_modified(&headers) {
        return Ok(r);
    }
    let options = image_options(&q)?;
    paint(state, reply, "dungeon_png", options, move |s| {
        Ok(build(s, &q)?.layout)
    })
    .await
}
