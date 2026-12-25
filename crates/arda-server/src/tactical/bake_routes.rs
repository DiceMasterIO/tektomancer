//! Handlers of the bake job API (1.0 task 04; see [`super::bake`]):
//!
//! - `POST /v1/tactical/bake` → `202 BakeAccepted` (`200` once finished);
//! - `GET /v1/tactical/bake/{id}` → `BakeStatus`;
//! - `GET /v1/tactical/bake/{id}/tiles/{z}/{x}/{y}.webp` → one tile
//!   (strong `ETag`, `Cache-Control: no-store`);
//! - `DELETE /v1/tactical/bake/{id}` → `204`, freeing the tiles.
//!
//! Each request logs one timing line.

use super::bake::{job_id, BakeRequest, BakeState};
use super::routes::{json_body, log};
use super::Hit;
use crate::error::{ServerError, ServerResult};
use crate::etag::{not_modified, tagged};
use crate::routes::{blocking, segments, webp_tile, Segments};
use crate::AppState;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, LOCATION};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use std::sync::Arc;
use std::time::Instant;

type Shared = State<Arc<AppState>>;

/// `Cache-Control` of baked tiles: the client stores them itself.
pub const BAKE_CACHE_CONTROL: &str = "no-store";

/// The bake routes; `max_body_bytes` bounds `POST /bake`.
pub fn routes(max_body_bytes: usize) -> Router<Arc<AppState>> {
    Router::new()
        .route(
            "/bake",
            post(submit).layer(DefaultBodyLimit::max(max_body_bytes)),
        )
        .route("/bake/{id}", get(status).delete(delete))
        .route("/bake/{id}/tiles/{z}/{x}/{y}", get(tile))
}

async fn submit(
    State(state): Shared,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> ServerResult<Response> {
    let start = Instant::now();
    let wanted = "POST /bake takes a BakeRequest as application/json";
    let body = json_body(&state, &headers, body, wanted)?;
    let request: BakeRequest =
        serde_json::from_slice(&body).map_err(|e| ServerError::BadRequest(e.to_string()))?;
    let n = body.len();
    let (id, parsed) = blocking(Arc::clone(&state), move |s| {
        let t = &s.tactical;
        let parsed = t.check_bake(&request, s.query.cells())?;
        let release = crate::versions::SERVER_VERSION;
        let id = job_id((release, t.world_seed()), t.library_version(), &parsed)?;
        Ok((id, parsed))
    })
    .await?;
    let detail = format!(
        "bake {id} cell {},{} ppsq={}",
        parsed.gx, parsed.gy, parsed.ppsq
    );
    let accepted = state.bake.submit(&state, id, parsed)?;
    log("bake", &detail, Hit::Miss, n, start);
    let status = match accepted.state {
        BakeState::Done | BakeState::Failed => StatusCode::OK,
        BakeState::Queued | BakeState::Running => StatusCode::ACCEPTED,
    };
    let location = HeaderValue::from_str(&accepted.status_url)
        .map_err(|e| ServerError::Internal(format!("location: {e}")))?;
    Ok((status, [(LOCATION, location)], Json(accepted)).into_response())
}

async fn status(State(state): Shared, path: Segments) -> ServerResult<Response> {
    let start = Instant::now();
    let p = segments(path, 1)?;
    let body = state.bake.status(&p[0])?;
    log("bake.status", &p[0], Hit::Miss, 0, start);
    Ok((
        [(CACHE_CONTROL, HeaderValue::from_static(BAKE_CACHE_CONTROL))],
        Json(body),
    )
        .into_response())
}

async fn delete(State(state): Shared, path: Segments) -> ServerResult<Response> {
    let start = Instant::now();
    let p = segments(path, 1)?;
    state.bake.delete(&p[0])?;
    log("bake.delete", &p[0], Hit::Miss, 0, start);
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn tile(State(state): Shared, headers: HeaderMap, path: Segments) -> ServerResult<Response> {
    let start = Instant::now();
    let p = segments(path, 4)?;
    let zxy = webp_tile("baked", &p[1], &p[2], &p[3])?;
    let encoded = state.bake.tile(&p[0], zxy)?;
    let detail = format!("{} tile {}/{}/{}", p[0], zxy.0, zxy.1, zxy.2);
    log("bake.tile", &detail, Hit::Miss, encoded.bytes.len(), start);
    if let Some(r) = not_modified(&headers, &encoded.etag, BAKE_CACHE_CONTROL) {
        return Ok(r);
    }
    let webp = ([(CONTENT_TYPE, "image/webp")], encoded.bytes.clone());
    Ok(tagged(webp, &encoded.etag, BAKE_CACHE_CONTROL))
}
