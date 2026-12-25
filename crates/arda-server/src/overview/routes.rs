//! The map images: `/v1/overview.png` and the slippy tiles of its pyramid,
//! the overview levels (`/v1/tiles/overview/…`) and the relief levels past
//! them (`/v1/tiles/relief/…`).

use super::{Overlay, Overview, Style, TileFormat};
use crate::error::{ServerError, ServerResult};
use crate::etag::{not_modified, tagged};
use crate::routes::{blocking, flag, params, segments, webp_tile, zxy, Params, Segments};
use crate::AppState;
use axum::extract::State;
use axum::http::header::CONTENT_TYPE;
use axum::http::HeaderMap;
use axum::response::Response;
use std::collections::BTreeMap;
use std::sync::Arc;

type Shared = State<Arc<AppState>>;

/// `Cache-Control` of every image: revalidate by `ETag`. The bytes depend
/// on the served world (seed, terrain, library), which the URL does not
/// name, so a browser must not reuse an image for an hour after the server
/// restarts on another world (review round 2 #44).
pub const IMAGE_CACHE_CONTROL: &str = "no-cache";

/// An image tagged with its request-keyed `etag` (review 3.6-11).
fn image(etag: &str, content_type: &'static str, bytes: &[u8]) -> Response {
    let body = ([(CONTENT_TYPE, content_type)], bytes.to_vec());
    tagged(body, etag, IMAGE_CACHE_CONTROL)
}

/// `?overlay=society|political|none`: the society layer (land use, roads,
/// settlements), that layer with the political one (realm edge bands and
/// borders), or neither, on overview renders and tiles; absent, it follows
/// the world (society when it has `society/`).
fn overlay(q: &BTreeMap<String, String>) -> ServerResult<Option<Overlay>> {
    q.get("overlay").map(|v| Overlay::parse(v)).transpose()
}

/// `/v1/overview.png`. `?labels=1` draws the gazetteer's names on it; they
/// are opt-in here and on by default on the tiles.
pub(crate) async fn png(
    State(state): Shared,
    headers: HeaderMap,
    query: Params,
) -> ServerResult<Response> {
    let q = params(query)?;
    let etag = state.tactical.etags().of_request("overview.png", &[], &q);
    if let Some(r) = not_modified(&headers, &etag, IMAGE_CACHE_CONTROL) {
        return Ok(r);
    }
    let quality = state
        .overview
        .quality(q.get("quality").map(String::as_str))?;
    let style = q
        .get("style")
        .map_or(Ok(Style::Atlas), |s| Style::parse(s))?;
    let overlay = Overview::overlay(&state.query, style, overlay(&q)?)?;
    let labels = flag(&q, "labels", false)?;
    let bytes = blocking(state, move |s| {
        s.overview.png(&s.query, quality, (style, overlay), labels)
    })
    .await?;
    Ok(image(&etag, "image/png", &bytes))
}

/// `/v1/tiles/overview/{z}/{x}/{y}.webp` (goal 68) and `.png`;
/// `?oblique=1` serves the opt-in oblique pyramid (goal 24) and `?labels=0`
/// leaves the gazetteer's names off (logic/17 §labels).
pub(crate) async fn tile(
    State(state): Shared,
    headers: HeaderMap,
    path: Segments,
    query: Params,
) -> ServerResult<Response> {
    let q = params(query)?;
    let style = if flag(&q, "oblique", false)? {
        Style::AtlasOblique
    } else {
        Style::Atlas
    };
    let labels = flag(&q, "labels", true)?;
    let overlay = Overview::overlay(&state.query, style, overlay(&q)?)?;
    let p = segments(path, 3)?;
    let etag = state.tactical.etags().of_request("overview.tile", &p, &q);
    if let Some(r) = not_modified(&headers, &etag, IMAGE_CACHE_CONTROL) {
        return Ok(r);
    }
    let (y, format) = TileFormat::split(&p[2]).ok_or_else(|| {
        ServerError::NotFound("overview tiles are served as {y}.webp or {y}.png".into())
    })?;
    let (z, x, y) = zxy(&p[0], &p[1], y)?;
    if z > 31 {
        return Err(ServerError::NotFound(format!(
            "zoom {z} is outside the pyramid"
        )));
    }
    let bytes = blocking(state, move |s| {
        s.overview
            .tile(&s.query, (z, x, y), (format, style, labels, overlay))
    })
    .await?;
    Ok(image(&etag, format.content_type(), &bytes))
}

/// `/v1/tiles/relief/{z}/{x}/{y}.webp`: mid-zoom relief past native zoom;
/// `?labels=0` as on [`tile`].
pub(crate) async fn relief_tile(
    State(state): Shared,
    headers: HeaderMap,
    path: Segments,
    query: Params,
) -> ServerResult<Response> {
    let q = params(query)?;
    let labels = flag(&q, "labels", true)?;
    let p = segments(path, 3)?;
    let etag = state.tactical.etags().of_request("relief.tile", &p, &q);
    if let Some(r) = not_modified(&headers, &etag, IMAGE_CACHE_CONTROL) {
        return Ok(r);
    }
    let (z, x, y) = webp_tile("relief", &p[0], &p[1], &p[2])?;
    let bytes = blocking(state, move |s| s.relief.tile(z, x, y, labels)).await?;
    Ok(image(&etag, "image/webp", &bytes))
}
