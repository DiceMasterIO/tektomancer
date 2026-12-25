//! Handlers for world-derived tactical maps (logic/16 §api-tactical):
//!
//! - `GET /v1/tactical/cell/{gx}/{gy}[?ppsq&demo_overlays&demo_at]`: JSON;
//! - `GET /v1/tactical/cell/{gx}/{gy}.png[?ppsq&grid&demo_overlays&demo_at]`;
//! - `GET /v1/tactical/cell/{gx}/{gy}/tiles/{z}/{x}/{y}.webp[?…]`;
//! - `GET /v1/tactical/window?gx0&gy0&w&h[&…]` (JSON),
//!   `GET /v1/tactical/window.png?…` and
//!   `GET /v1/tactical/window/tiles/{z}/{x}/{y}.webp?…` (the pyramid the
//!   JSON's `tiles` describes), up to 3 × 3 cells, or by squares with
//!   `?gsx&gsy&w&h` (for example a 32 × 32 quarter block);
//! - `GET /v1/tactical/library`: the catalogue summary.
//!
//! `world_grade=1` (opt-in, goal 49) pulls the images' ground and water
//! toward the world map's colours ([`super::world_grade`]).
//!
//! `demo_overlays=1` composes the synthetic ways, fields and town samples
//! anchored at `demo_at=gx,gy` (default: the requested cell, or the
//! window's first cell), until settlement data is integrated.

use super::block::BlockRequest;
use super::cells::MAX_WINDOW_CELLS;
use super::routes::{self, log, Reply};
use super::{Hit, DEFAULT_PPSQ};
use crate::error::{ServerError, ServerResult};
use crate::routes::{blocking, flag, params, parse, segments, value, webp_tile, Params, Segments};
use crate::AppState;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::Json;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

type Shared = State<Arc<AppState>>;

/// Extra ppsq values world images may use: overview renders of cells and
/// windows (a 3 × 3 window at 128 would exceed the render limit).
pub(crate) const WINDOW_PPSQ: [u32; 2] = [16, 32];
/// Default ppsq of `/window.png`.
const WINDOW_DEFAULT_PPSQ: u32 = 32;

/// Parsed world-map options.
pub(super) struct Opts {
    ppsq: u32,
    grid: bool,
    demo: bool,
    demo_at: Option<[i64; 2]>,
    /// Opt-in world grade (goal 49).
    world_grade: bool,
}

impl Opts {
    /// `r` with the demo overlays when they are asked for, anchored at
    /// `demo_at` or else at the window's first cell.
    fn overlaid(&self, mut r: BlockRequest) -> BlockRequest {
        if self.demo {
            let first = [r.gsx0.div_euclid(64), r.gsy0.div_euclid(64)];
            r.demo_at = Some(self.demo_at.unwrap_or(first));
        }
        r
    }
}

pub(super) fn opts(q: &BTreeMap<String, String>, default_ppsq: u32) -> ServerResult<Opts> {
    let ppsq = routes::ppsq(q, &WINDOW_PPSQ, default_ppsq)?;
    let demo_at = q
        .get("demo_at")
        .map(|t| {
            let bad = || ServerError::BadRequest(format!("demo_at must be GX,GY, not {t:?}"));
            let (a, b) = t.split_once(',').ok_or_else(bad)?;
            let n = |v: &str| v.trim().parse::<i64>().map_err(|_| bad());
            Ok::<_, ServerError>([n(a)?, n(b)?])
        })
        .transpose()?;
    Ok(Opts {
        ppsq,
        grid: flag(q, "grid", false)?,
        demo: flag(q, "demo_overlays", false)?,
        demo_at,
        world_grade: flag(q, "world_grade", false)?,
    })
}

/// World extent in cells and in squares.
pub(super) fn extent(state: &AppState) -> ((u32, u32), (i64, i64)) {
    let (w, h) = state.query.cells();
    ((w, h), (i64::from(w) * 64, i64::from(h) * 64))
}

/// The global cell of two path segments.
pub(super) fn cell_of(state: &AppState, gx: &str, gy: &str) -> ServerResult<(u32, u32)> {
    let at = state.query.place(parse("gx", gx)?, parse("gy", gy)?)?;
    Ok((at.gx, at.gy))
}

/// The window of cell `(gx, gy)`.
pub(super) fn request(gx: u32, gy: u32, o: &Opts) -> BlockRequest {
    o.overlaid(BlockRequest::cell(gx, gy))
}

/// What a world route sends of its window.
enum Part {
    /// The JSON body.
    Body,
    /// The whole image.
    Png,
    /// Tile `(z, x, y)` of the image's pyramid.
    Tile((u32, u32, u32)),
}

/// Composes or draws `part` of `req` on the blocking pool and replies with
/// it; `route` and `detail` go to the log line.
async fn send(
    state: Arc<AppState>,
    reply: Reply,
    (route, detail): (&str, String),
    (req, o): (BlockRequest, Opts),
    part: Part,
) -> ServerResult<Response> {
    let (_, world) = extent(&state);
    let (out, content_type) = blocking(state, move |s| {
        let t = &s.tactical;
        Ok(match part {
            Part::Body => (t.world_body(&req, world, o.ppsq)?, "application/json"),
            Part::Png => {
                let look = (o.grid, o.world_grade);
                (t.world_png_look(&req, world, o.ppsq, look)?, "image/png")
            }
            Part::Tile(zxy) => {
                let look = (o.ppsq, o.grid, o.world_grade);
                (t.world_tile_look(&req, world, look, zxy)?, "image/webp")
            }
        })
    })
    .await?;
    Ok(reply.encoded(route, &detail, out, content_type))
}

/// `GET /cell/{gx}/{gy}` (JSON) and `GET /cell/{gx}/{gy}.png`.
pub(super) async fn cell(
    State(state): Shared,
    headers: HeaderMap,
    path: Segments,
    query: Params,
) -> ServerResult<Response> {
    let start = Instant::now();
    let p = segments(path, 2)?;
    let (gy, route, part) = match p[1].strip_suffix(".png") {
        Some(gy) => (gy, "cell.png", Part::Png),
        None => (p[1].as_str(), "cell", Part::Body),
    };
    let (gx, gy) = cell_of(&state, &p[0], gy)?;
    let q = params(query)?;
    let o = opts(&q, DEFAULT_PPSQ)?;
    let reply = Reply::of_request(&state, start, "cell", &p, &q);
    if let Some(r) = reply.not_modified(&headers) {
        return Ok(r);
    }
    let req = request(gx, gy, &o);
    let detail = format!(
        "cell {gx},{gy} ppsq={} demo={}",
        o.ppsq,
        u8::from(req.demo_at.is_some())
    );
    send(state, reply, (route, detail), (req, o), part).await
}

/// `GET /cell/{gx}/{gy}/tiles/{z}/{x}/{y}.webp`.
pub(super) async fn cell_tile(
    State(state): Shared,
    headers: HeaderMap,
    path: Segments,
    query: Params,
) -> ServerResult<Response> {
    let start = Instant::now();
    let p = segments(path, 5)?;
    let (gx, gy) = cell_of(&state, &p[0], &p[1])?;
    let zxy = webp_tile("tactical", &p[2], &p[3], &p[4])?;
    let q = params(query)?;
    let o = opts(&q, DEFAULT_PPSQ)?;
    let reply = Reply::of_request(&state, start, "cell.tile", &p, &q);
    if let Some(r) = reply.not_modified(&headers) {
        return Ok(r);
    }
    let detail = format!(
        "cell {gx},{gy} tile {}/{}/{} ppsq={}",
        zxy.0, zxy.1, zxy.2, o.ppsq
    );
    let window = (request(gx, gy, &o), o);
    send(state, reply, ("cell.tile", detail), window, Part::Tile(zxy)).await
}

/// The window of `?gx0&gy0&w&h` (cells; `w`, `h` in `1..=3`), or of
/// `?gsx&gsy&w&h` (squares, logic/16 §api-tactical; `w`, `h` in
/// `1..=192`), for example a quarter block of 32 × 32 squares.
fn window_request(
    state: &AppState,
    q: &BTreeMap<String, String>,
    o: &Opts,
) -> ServerResult<BlockRequest> {
    let get = |k: &str| -> ServerResult<u32> {
        value(q, k)?.ok_or_else(|| ServerError::BadRequest(format!("missing ?{k}=")))
    };
    let squares = q.contains_key("gsx") || q.contains_key("gsy");
    let (x0, y0, w, h) = if squares {
        (get("gsx")?, get("gsy")?, get("w")?, get("h")?)
    } else {
        let (gx0, gy0, w, h) = (get("gx0")?, get("gy0")?, get("w")?, get("h")?);
        if !(1..=MAX_WINDOW_CELLS).contains(&w) || !(1..=MAX_WINDOW_CELLS).contains(&h) {
            return Err(ServerError::PayloadTooLarge(format!(
                "a window is 1..={MAX_WINDOW_CELLS} cells a side, not {w}x{h}"
            )));
        }
        let cells = |v: u32| v.saturating_mul(64);
        (cells(gx0), cells(gy0), cells(w), cells(h))
    };
    let side = MAX_WINDOW_CELLS * 64;
    if !(1..=side).contains(&w) || !(1..=side).contains(&h) {
        return Err(ServerError::PayloadTooLarge(format!(
            "a window is 1..={side} squares a side, not {w}x{h}"
        )));
    }
    let (_, (sw, sh)) = extent(state);
    if i64::from(x0) + i64::from(w) > sw || i64::from(y0) + i64::from(h) > sh {
        return Err(ServerError::OutOfRange(format!(
            "window {x0},{y0} {w}x{h} (squares) leaves the {sw}x{sh}-square world"
        )));
    }
    Ok(o.overlaid(BlockRequest {
        gsx0: i64::from(x0),
        gsy0: i64::from(y0),
        w,
        h,
        demo_at: None,
    }))
}

/// Replies with `part` of the window the query names. `route` keys the
/// `ETag`, with the path segments `p`, and names the log line.
async fn window_part(
    state: Arc<AppState>,
    headers: &HeaderMap,
    (route, p): (&str, &[String]),
    query: Params,
    part: Part,
) -> ServerResult<Response> {
    let start = Instant::now();
    let q = params(query)?;
    let o = opts(&q, WINDOW_DEFAULT_PPSQ)?;
    let req = window_request(&state, &q, &o)?;
    let reply = Reply::of_request(&state, start, route, p, &q);
    if let Some(r) = reply.not_modified(headers) {
        return Ok(r);
    }
    let window = format!("window {},{} {}x{}", req.gsx0, req.gsy0, req.w, req.h);
    let detail = match part {
        Part::Body => window,
        Part::Png => format!("{window} ppsq={}", o.ppsq),
        Part::Tile((z, x, y)) => format!("{window} tile {z}/{x}/{y} ppsq={}", o.ppsq),
    };
    send(state, reply, (route, detail), (req, o), part).await
}

/// `GET /window` (JSON).
pub(super) async fn window(
    State(state): Shared,
    headers: HeaderMap,
    query: Params,
) -> ServerResult<Response> {
    window_part(state, &headers, ("window", &[]), query, Part::Body).await
}

/// `GET /window/tiles/{z}/{x}/{y}.webp`: the pyramid that `/window`'s
/// `tiles` describes, cut from the `/window.png` render (same key).
pub(super) async fn window_tile(
    State(state): Shared,
    headers: HeaderMap,
    path: Segments,
    query: Params,
) -> ServerResult<Response> {
    let p = segments(path, 3)?;
    let tile = Part::Tile(webp_tile("tactical", &p[0], &p[1], &p[2])?);
    window_part(state, &headers, ("window.tile", &p), query, tile).await
}

/// `GET /window.png`.
pub(super) async fn window_png(
    State(state): Shared,
    headers: HeaderMap,
    query: Params,
) -> ServerResult<Response> {
    window_part(state, &headers, ("window.png", &[]), query, Part::Png).await
}

/// `GET /library`.
pub(super) async fn library(State(state): Shared) -> Response {
    let start = Instant::now();
    let body = super::library_dto::summarise(state.tactical.library());
    log("library", "-", Hit::Hit, 0, start);
    Json(body).into_response()
}
