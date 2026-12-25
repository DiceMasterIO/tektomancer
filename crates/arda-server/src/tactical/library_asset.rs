//! `GET /v1/tactical/library/asset/{id}.png`: the image of any asset in the
//! loaded (stacked) library, so a consumer can draw effect and damage art
//! (1.0 task 05).

use super::routes::Reply;
use super::{Encoded, Hit};
use crate::error::{ServerError, ServerResult};
use crate::routes::{segments, Segments};
use crate::AppState;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use std::sync::Arc;
use std::time::Instant;

/// Longest asset id accepted.
const MAX_ID_LEN: usize = 96;

/// Whether `id` looks like an asset id: lowercase letters, digits, `_` and
/// `.`, with no empty part (`prop.barrel`, `effect.frost.0`).
fn well_formed(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
        && id.split('.').all(|part| !part.is_empty())
}

/// `GET /library/asset/{file}`: `file` is the asset id plus `.png`.
pub(super) async fn asset_png(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    path: Segments,
) -> ServerResult<Response> {
    let start = Instant::now();
    let p = segments(path, 1)?;
    let id = p[0]
        .strip_suffix(".png")
        .filter(|id| well_formed(id))
        .ok_or_else(|| {
            ServerError::BadRequest(format!(
                "{:?} is not an asset image name; expected `<asset id>.png`",
                p[0]
            ))
        })?;
    let reply = Reply::new(state.tactical.etags().of("library.asset", &[&id]), start);
    if let Some(r) = reply.not_modified(&headers) {
        return Ok(r);
    }
    let lib = state.tactical.library();
    let img = lib
        .asset(id)
        .and_then(|a| lib.image(&a.id))
        .ok_or_else(|| ServerError::NotFound(format!("no asset {id:?} in the library")))?;
    let png = super::encode::encode_png(img.width, img.height, &img.data)?;
    let out = (Arc::new(Encoded::new(png)), Hit::Miss);
    Ok(reply.encoded("library.asset", id, out, "image/png"))
}
