//! `/v1/tactical` handlers. Every image response carries a strong `ETag`,
//! `Cache-Control`, `X-Tektomancer-Cache: hit|miss` and `Server-Timing`, and each
//! request logs one timing line to stderr.

use super::{Anchor, Encoded, Hit, DEFAULT_PPSQ, PPSQ_OPTIONS};
use crate::error::{ServerError, ServerResult};
use crate::routes::{blocking, flag, params, segments, value, webp_tile, Params, Segments};
use crate::AppState;
use axum::body::{Body, Bytes};
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;
use tektomancer_tactical::TacticalLayout;

type Shared = State<Arc<AppState>>;

/// `X-Tektomancer-Cache`: whether an image came from cache.
pub const X_TEKTOMANCER_CACHE: HeaderName = HeaderName::from_static("x-tektomancer-cache");
const SERVER_TIMING: HeaderName = HeaderName::from_static("server-timing");
/// `Cache-Control` of every tactical and site body and image (logic/16
/// §api-cache): revalidate by `ETag`, since the bytes depend on the world
/// and library version, which the URL does not name (review round 2 #44).
const TACTICAL_CACHE_CONTROL: &str = "no-cache";

/// The `/v1/tactical` routes; `max_body_bytes` bounds `POST /render`.
pub fn router(max_body_bytes: usize) -> Router<Arc<AppState>> {
    Router::new()
        .route("/layouts", get(layouts))
        .route("/layout/{file}", get(layout))
        .route("/layout/{name}/tiles/{z}/{x}/{y}", get(tile))
        .route(
            "/render",
            post(render_posted).layer(DefaultBodyLimit::max(max_body_bytes)),
        )
        .route("/cell/{gx}/{gy}", get(super::world_routes::cell))
        .route("/cell/{gx}/{gy}/scene", get(super::scene::cell_scene))
        .route(
            "/cell/{gx}/{gy}/tiles/{z}/{x}/{y}",
            get(super::world_routes::cell_tile),
        )
        .route("/window", get(super::world_routes::window))
        .route("/window.png", get(super::world_routes::window_png))
        .route(
            "/window/tiles/{z}/{x}/{y}",
            get(super::world_routes::window_tile),
        )
        .route("/library", get(super::world_routes::library))
        .route(
            "/library/asset/{file}",
            get(super::library_asset::asset_png),
        )
        .route("/prefetch", post(prefetch))
        .merge(super::bake_routes::routes(max_body_bytes))
        .route("/dungeon", get(super::dungeon::dungeon))
        .route("/dungeon.png", get(super::dungeon::dungeon_png))
        .route("/dungeon/scene", get(super::dungeon::dungeon_scene))
}

/// `POST /v1/tactical/prefetch`: queues the neighbours of a cell for the
/// background workers and answers `202` at once (goal 67).
async fn prefetch(
    State(state): Shared,
    body: Result<Json<super::prefetch::PrefetchRequest>, axum::extract::rejection::JsonRejection>,
) -> ServerResult<Response> {
    let start = Instant::now();
    let Json(request) = body.map_err(|e| {
        if e.status() == StatusCode::UNSUPPORTED_MEDIA_TYPE {
            ServerError::UnsupportedMediaType(e.body_text())
        } else {
            ServerError::BadRequest(e.body_text())
        }
    })?;
    let accepted = state.prefetch.submit(&state, &request)?;
    log(
        "prefetch",
        &format!(
            "cell {},{} radius={}",
            request.gx, request.gy, accepted.radius
        ),
        Hit::Miss,
        accepted.cells.len(),
        start,
    );
    Ok((StatusCode::ACCEPTED, Json(accepted)).into_response())
}

/// `?ppsq=`, checked by [`served_ppsq`]; `default` when absent.
pub(super) fn ppsq(q: &BTreeMap<String, String>, extra: &[u32], default: u32) -> ServerResult<u32> {
    served_ppsq(value(q, "ppsq")?.unwrap_or(default), extra)
}

/// `v` if it is one of [`PPSQ_OPTIONS`] or of the `extra` sizes a route also
/// draws.
pub(super) fn served_ppsq(v: u32, extra: &[u32]) -> ServerResult<u32> {
    if PPSQ_OPTIONS.contains(&v) || extra.contains(&v) {
        return Ok(v);
    }
    let extra = if extra.is_empty() {
        String::new()
    } else {
        format!(" {extra:?}")
    };
    Err(ServerError::BadRequest(format!(
        "ppsq must be one of {PPSQ_OPTIONS:?}{extra}, not {v}"
    )))
}

/// The options of a layout's image, `?ppsq=64|96|128&grid=0|1`.
pub(crate) fn image_options(q: &BTreeMap<String, String>) -> ServerResult<(u32, bool)> {
    Ok((ppsq(q, &[], DEFAULT_PPSQ)?, flag(q, "grid", false)?))
}

/// `?origin=X,Y` in world squares.
fn origin(q: &BTreeMap<String, String>) -> ServerResult<Option<Anchor>> {
    q.get("origin")
        .map(|o| Anchor::parse_origin(o).map_err(ServerError::BadRequest))
        .transpose()
}

/// The image options of a built-in layout; `origin` is refused (it only
/// applies to `POST /render`).
fn named_options(q: &BTreeMap<String, String>) -> ServerResult<(u32, bool)> {
    let origin = origin(q)?;
    let options = image_options(q)?;
    if origin.is_some() {
        return Err(ServerError::BadRequest(
            "origin applies only to POST /v1/tactical/render".into(),
        ));
    }
    Ok(options)
}

const fn hit_text(hit: Hit) -> &'static str {
    match hit {
        Hit::Hit => "hit",
        Hit::Miss => "miss",
    }
}

pub(crate) fn log(route: &str, detail: &str, hit: Hit, bytes: usize, start: Instant) -> f64 {
    let ms = start.elapsed().as_secs_f64() * 1e3;
    let hit = hit_text(hit);
    eprintln!("tektomancer-server tactical {route} {detail} cache={hit} bytes={bytes} {ms:.3} ms");
    ms
}

/// The reply of a tactical or site route to one request: the request-keyed
/// `ETag` it travels with (review 3.6-11) and when the request arrived.
pub(crate) struct Reply {
    etag: String,
    start: Instant,
}

impl Reply {
    /// The reply tagged `etag` to a request that arrived at `start`.
    pub(crate) const fn new(etag: String, start: Instant) -> Self {
        Self { etag, start }
    }

    /// The reply of `route` to its path segments `p` and query `q`.
    pub(crate) fn of_request(
        state: &AppState,
        start: Instant,
        route: &str,
        p: &[String],
        q: &BTreeMap<String, String>,
    ) -> Self {
        Self::new(state.tactical.etags().of_request(route, p, q), start)
    }

    /// The `304` of a client that holds this reply, before any work is done.
    pub(crate) fn not_modified(&self, headers: &HeaderMap) -> Option<Response> {
        let mut r = crate::etag::not_modified(headers, &self.etag, TACTICAL_CACHE_CONTROL)?;
        r.headers_mut()
            .insert(X_TEKTOMANCER_CACHE, HeaderValue::from_static("hit"));
        Some(r)
    }

    /// `body`, tagged.
    pub(crate) fn body(&self, body: impl IntoResponse) -> Response {
        crate::etag::tagged(body, &self.etag, TACTICAL_CACHE_CONTROL)
    }

    /// An encoded image or body, tagged, with its `X-Tektomancer-Cache` and
    /// `Server-Timing`; logs the request as `route` with `detail`.
    pub(crate) fn encoded(
        &self,
        route: &str,
        detail: &str,
        (encoded, hit): (Arc<Encoded>, Hit),
        content_type: &'static str,
    ) -> Response {
        let ms = log(route, detail, hit, encoded.bytes.len(), self.start);
        let timing = HeaderValue::from_str(&format!("tactical;dur={ms:.3}"))
            .unwrap_or(HeaderValue::from_static("tactical"));
        let mut response = self.body(Body::from(encoded.bytes.clone()));
        let h = response.headers_mut();
        h.insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
        h.insert(X_TEKTOMANCER_CACHE, HeaderValue::from_static(hit_text(hit)));
        h.insert(SERVER_TIMING, timing);
        response
    }
}

async fn layouts(State(state): Shared) -> Response {
    let start = Instant::now();
    let body = state.tactical.listing();
    log("layouts", "-", Hit::Hit, 0, start);
    Json(body).into_response()
}

async fn layout(
    State(state): Shared,
    headers: HeaderMap,
    path: Segments,
    query: Params,
) -> ServerResult<Response> {
    let start = Instant::now();
    let p = segments(path, 1)?;
    let q = params(query)?;
    let t = &state.tactical;
    let Some(name) = p[0].strip_suffix(".png") else {
        let reply = Reply::of_request(&state, start, "layout", &p, &q);
        if let Some(r) = reply.not_modified(&headers) {
            return Ok(r);
        }
        return Ok(reply.body(Json(t.named(&p[0])?)));
    };
    let (ppsq, grid) = named_options(&q)?;
    let name = name.to_owned();
    let key = t.key(t.named(&name)?, Anchor::Name(name.clone()), ppsq, grid)?;
    let reply = Reply::new(t.key_etag(&key, "png"), start);
    if let Some(r) = reply.not_modified(&headers) {
        return Ok(r);
    }
    let detail = format!("png {name} ppsq={ppsq} grid={}", u8::from(grid));
    let out = blocking(state, move |s| {
        s.tactical.png(s.tactical.named(&name)?, &key)
    })
    .await?;
    Ok(reply.encoded("layout", &detail, out, "image/png"))
}

async fn tile(
    State(state): Shared,
    headers: HeaderMap,
    path: Segments,
    query: Params,
) -> ServerResult<Response> {
    let start = Instant::now();
    let p = segments(path, 4)?;
    let (z, x, y) = webp_tile("tactical", &p[1], &p[2], &p[3])?;
    let (ppsq, grid) = named_options(&params(query)?)?;
    let name = p[0].clone();
    let t = &state.tactical;
    let key = t.key(t.named(&name)?, Anchor::Name(name.clone()), ppsq, grid)?;
    let reply = Reply::new(t.key_etag(&key, &format!("tile/{z}/{x}/{y}")), start);
    if let Some(r) = reply.not_modified(&headers) {
        return Ok(r);
    }
    let detail = format!(
        "tile {name} {z}/{x}/{y} ppsq={ppsq} grid={}",
        u8::from(grid)
    );
    let out = blocking(state, move |s| {
        s.tactical.tile(s.tactical.named(&name)?, &key, (z, x, y))
    })
    .await?;
    Ok(reply.encoded("tile", &detail, out, "image/webp"))
}

/// The body of a JSON `POST`; `wanted` is the message of the `415` any other
/// content type gets. A JSON content type forces a CORS preflight, so pages
/// on other origins cannot fire renders with a "simple" text/plain POST.
pub(super) fn json_body(
    state: &AppState,
    headers: &HeaderMap,
    body: Result<Bytes, BytesRejection>,
    wanted: &str,
) -> ServerResult<Bytes> {
    let body = body.map_err(|e| {
        if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
            let limit = state.tactical.limits().max_body_bytes;
            ServerError::PayloadTooLarge(format!("request body exceeds {limit} bytes"))
        } else {
            ServerError::BadRequest(e.body_text())
        }
    })?;
    let json = headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"));
    if json {
        Ok(body)
    } else {
        Err(ServerError::UnsupportedMediaType(wanted.into()))
    }
}

async fn render_posted(
    State(state): Shared,
    headers: HeaderMap,
    query: Params,
    body: Result<Bytes, BytesRejection>,
) -> ServerResult<Response> {
    let start = Instant::now();
    let wanted = "POST /render takes a layout as application/json";
    let body = json_body(&state, &headers, body, wanted)?;
    let q = params(query)?;
    let origin = origin(&q)?;
    let (ppsq, grid) = image_options(&q)?;
    let text = std::str::from_utf8(&body)
        .map_err(|_| ServerError::BadRequest("layout body is not UTF-8".into()))?;
    let layout =
        TacticalLayout::from_json(text).map_err(|e| ServerError::BadRequest(e.to_string()))?;
    let anchor = origin.unwrap_or_else(|| Anchor::Name(layout.name.clone()));
    let detail = format!(
        "render {} {}x{} {anchor} ppsq={ppsq} grid={}",
        layout.name,
        layout.width,
        layout.height,
        u8::from(grid)
    );
    // Keyed by the render, so a revalidation renders nothing and a posted
    // built-in layout shares the named route's tag (review 3.6-11).
    let key = state.tactical.key(&layout, anchor, ppsq, grid)?;
    let reply = Reply::new(state.tactical.key_etag(&key, "png"), start);
    if let Some(r) = reply.not_modified(&headers) {
        return Ok(r);
    }
    let out = blocking(state, move |s| {
        let t = &s.tactical;
        t.admit(&layout, ppsq)?;
        t.png(&layout, &key)
    })
    .await?;
    Ok(reply.encoded("render", &detail, out, "image/png"))
}
