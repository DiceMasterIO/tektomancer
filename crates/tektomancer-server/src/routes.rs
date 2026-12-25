//! The `/v1` axum router. Handlers parse, then run world work on the blocking pool.

use crate::columnar;
use crate::contract::{CellSample, PointSample, CONTRACT_VERSION};
use crate::dto::{self, AreaLakes, AreaRivers, Health, Origin, TilePyramidDto, WorldInfo};
use crate::error::{ServerError, ServerResult};
use crate::query::outside_area;
use crate::AppState;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::header::{CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderValue, Method};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use std::collections::BTreeMap;
use std::str::FromStr;
use std::sync::Arc;
use tower_http::cors::{AllowOrigin, CorsLayer};

type Shared = State<Arc<AppState>>;
pub(crate) type Params =
    Result<Query<BTreeMap<String, String>>, axum::extract::rejection::QueryRejection>;
pub(crate) type Segments = Result<Path<Vec<String>>, axum::extract::rejection::PathRejection>;

/// Builds the router with CORS for localhost development origins.
pub fn router(state: Arc<AppState>) -> Router {
    let v1 = Router::new()
        .route("/health", get(health))
        .route("/world", get(world))
        .route("/cell/{gx}/{gy}", get(cell))
        .route("/area/{ax}/{ay}/cells", get(area_cells))
        .route("/area/{ax}/{ay}/rivers", get(area_rivers))
        .route("/area/{ax}/{ay}/lakes", get(area_lakes))
        .route("/point", get(point))
        .route("/overview.png", get(crate::overview::routes::png))
        .route(
            "/tiles/overview/{z}/{x}/{y}",
            get(crate::overview::routes::tile),
        )
        .route(
            "/tiles/relief/{z}/{x}/{y}",
            get(crate::overview::routes::relief_tile),
        )
        .route(
            "/npc/population",
            post(crate::npc::population_route)
                .layer(DefaultBodyLimit::max(crate::npc::MAX_BODY_BYTES)),
        )
        .route(
            "/npc/generate",
            post(crate::npc::generate_route)
                .layer(DefaultBodyLimit::max(crate::npc::MAX_GENERATE_BODY_BYTES)),
        )
        .route("/npc/occupations", get(crate::npc::occupations_route))
        .route("/npc/demo", get(crate::npc::demo_route))
        .route("/npc/demo/{npc_id}", get(crate::npc::demo_npc_route))
        .route("/npc/{npc_id}", get(crate::npcs::one))
        .route("/npcs", get(crate::npcs::list))
        .route(
            "/buildings/{building}/residents",
            get(crate::npcs::residents),
        )
        .route("/buildings/{building}/workers", get(crate::npcs::workers))
        .route("/settlements", get(crate::people::list))
        .route("/settlements/{id}", get(crate::people::one))
        .route("/settlements/{id}/plan", get(crate::people::plan))
        .route("/settlements/{id}/npcs", get(crate::people::npcs))
        .route("/gazetteer", get(crate::gazetteer::get))
        .route("/realms", get(crate::realms::list))
        .route("/realms/{id}", get(crate::realms::one))
        .route("/sites", get(crate::sites::routes::list))
        .route("/sites/{id}", get(crate::sites::routes::one))
        .route(
            "/sites/{id}/levels/{file}",
            get(crate::sites::routes::level_or_png),
        )
        .route(
            "/sites/{id}/levels/{n}/scene",
            get(crate::sites::routes::scene),
        )
        .route("/schema", get(crate::schema::routes::index))
        .route("/schema/{name}", get(crate::schema::routes::one))
        .nest(
            "/tactical",
            crate::tactical::routes::router(state.tactical.limits().max_body_bytes),
        );
    Router::new()
        .nest("/v1", v1)
        .fallback(not_found)
        .layer(cors())
        .with_state(state)
}

/// Whether `origin` is `http(s)://localhost`, `127.0.0.1` or `[::1]`, any port.
#[must_use]
pub fn is_local_origin(origin: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(origin) else {
        return false;
    };
    let Some(rest) = text
        .strip_prefix("http://")
        .or_else(|| text.strip_prefix("https://"))
    else {
        return false;
    };
    let host = if rest.starts_with('[') {
        rest.split_inclusive(']').next().unwrap_or("")
    } else {
        rest.split(':').next().unwrap_or("")
    };
    let port_ok = rest[host.len()..]
        .strip_prefix(':')
        .map_or(rest.len() == host.len(), |p| {
            !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())
        });
    matches!(host, "localhost" | "127.0.0.1" | "[::1]") && port_ok
}

fn cors() -> CorsLayer {
    CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(|origin: &HeaderValue, _| {
            is_local_origin(origin.as_bytes())
        }))
        .allow_methods([
            Method::GET,
            Method::HEAD,
            Method::POST,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([CONTENT_TYPE, IF_NONE_MATCH])
        .expose_headers([
            ETAG,
            crate::tactical::routes::X_TEKTOMANCER_CACHE,
            axum::http::header::LOCATION,
            crate::sheet_map::X_TEKTOMANCER_SHEET_MAPPING,
        ])
}

pub(crate) async fn blocking<T: Send + 'static>(
    state: Arc<AppState>,
    work: impl FnOnce(&AppState) -> ServerResult<T> + Send + 'static,
) -> ServerResult<T> {
    // Dropping this future (the client went away) cancels the work's
    // queued stages (review 3.6-2; `crate::flight`).
    let cancel = crate::flight::Cancel::default();
    let armed = cancel.on_drop();
    let out = tokio::task::spawn_blocking(move || cancel.scope(|| work(&state))).await;
    armed.disarm();
    out.map_err(|e| ServerError::Internal(format!("worker: {e}")))?
}

pub(crate) fn segments(path: Segments, count: usize) -> ServerResult<Vec<String>> {
    let Path(parts) = path.map_err(|e| ServerError::BadRequest(e.body_text()))?;
    if parts.len() == count {
        Ok(parts)
    } else {
        Err(ServerError::BadRequest("unexpected path parameters".into()))
    }
}

pub(crate) fn parse<T: FromStr>(name: &str, text: &str) -> ServerResult<T> {
    text.parse().map_err(|_| {
        ServerError::BadRequest(format!(
            "{name} {text:?} is not a valid {}",
            std::any::type_name::<T>()
        ))
    })
}

pub(crate) fn params(query: Params) -> ServerResult<BTreeMap<String, String>> {
    query
        .map(|Query(q)| q)
        .map_err(|e| ServerError::BadRequest(e.body_text()))
}

/// The query value `name`, when present.
pub(crate) fn value<T: FromStr>(
    q: &BTreeMap<String, String>,
    name: &str,
) -> ServerResult<Option<T>> {
    q.get(name).map(|text| parse(name, text)).transpose()
}

/// A `0`/`1` query flag, `default` when absent.
pub(crate) fn flag(q: &BTreeMap<String, String>, name: &str, default: bool) -> ServerResult<bool> {
    match q.get(name).map(String::as_str) {
        None => Ok(default),
        Some("0") => Ok(false),
        Some("1") => Ok(true),
        Some(other) => Err(ServerError::BadRequest(format!(
            "{name} must be 0 or 1, not {other:?}"
        ))),
    }
}

/// `?bbox=x0,y0,x1,y1`, a box in world metres.
pub(crate) fn bbox(q: &BTreeMap<String, String>) -> ServerResult<Option<[i64; 4]>> {
    let Some(text) = q.get("bbox") else {
        return Ok(None);
    };
    let n: Vec<i64> = text
        .split(',')
        .map(|v| v.trim().parse::<i64>())
        .collect::<Result<_, _>>()
        .map_err(|_| ServerError::BadRequest("`bbox` is x0,y0,x1,y1 in metres".into()))?;
    match n[..] {
        [x0, y0, x1, y1] if x0 <= x1 && y0 <= y1 => Ok(Some([x0, y0, x1, y1])),
        _ => Err(ServerError::BadRequest(
            "`bbox` is x0,y0,x1,y1 in metres with x0 <= x1 and y0 <= y1".into(),
        )),
    }
}

/// A tile address.
pub(crate) fn zxy(z: &str, x: &str, y: &str) -> ServerResult<(u32, u32, u32)> {
    Ok((parse("z", z)?, parse("x", x)?, parse("y", y)?))
}

/// The address `{z}/{x}/{y}.webp`; `what` names the tiles in the `404` a
/// `file` of any other kind gets.
pub(crate) fn webp_tile(what: &str, z: &str, x: &str, file: &str) -> ServerResult<(u32, u32, u32)> {
    let y = file
        .strip_suffix(".webp")
        .ok_or_else(|| ServerError::NotFound(format!("{what} tiles are served as {{y}}.webp")))?;
    zxy(z, x, y)
}

async fn not_found() -> ServerError {
    ServerError::NotFound("no such route; every endpoint lives under /v1".into())
}

async fn health(State(state): Shared) -> Json<Health> {
    Json(Health {
        status: "ok".into(),
        contract_version: CONTRACT_VERSION,
        seed: state.query.world().seed().to_string(),
        server_version: crate::versions::SERVER_VERSION.to_owned(),
    })
}

async fn world(State(state): Shared) -> Json<WorldInfo> {
    let tiles = TilePyramidDto {
        relief_max_zoom: state.relief.max_zoom(),
        ..state.overview.pyramid()
    };
    Json(WorldInfo::new(&state.query, tiles))
}

async fn cell(State(state): Shared, path: Segments) -> ServerResult<Json<CellSample>> {
    let p = segments(path, 2)?;
    let (gx, gy) = (parse::<u32>("gx", &p[0])?, parse::<u32>("gy", &p[1])?);
    blocking(state, move |s| s.query.cell(gx, gy))
        .await
        .map(Json)
}

fn area_coords(path: Segments) -> ServerResult<(i32, i32)> {
    let p = segments(path, 2)?;
    Ok((parse("ax", &p[0])?, parse("ay", &p[1])?))
}

async fn area_cells(State(state): Shared, path: Segments, query: Params) -> ServerResult<Response> {
    let (ax, ay) = area_coords(path)?;
    let binary = match params(query)?.get("format").map(String::as_str) {
        None | Some("json") => false,
        Some("bin") => true,
        Some(other) => {
            return Err(ServerError::BadRequest(format!(
                "format must be json or bin, not {other:?}"
            )))
        }
    };
    // The build is the server's largest transient allocation; admission
    // counts `area_builds` of them, so the permit covers building and encoding.
    let _slot = state
        .area_builds
        .acquire()
        .await
        .map_err(|_| ServerError::Internal("area build gate closed".into()))?;
    let bytes = blocking(Arc::clone(&state), move |s| {
        let body = columnar::build(&s.query.area_samples(ax, ay)?)?;
        if binary {
            columnar::encode(&body)
        } else {
            serde_json::to_vec(&body).map_err(|e| ServerError::Internal(format!("json: {e}")))
        }
    })
    .await?;
    let kind = if binary {
        "application/octet-stream"
    } else {
        "application/json"
    };
    Ok(([(CONTENT_TYPE, HeaderValue::from_static(kind))], bytes).into_response())
}

fn origin(ax: i32, ay: i32) -> ServerResult<Origin> {
    let o = |a: i32| {
        u32::try_from(a)
            .ok()
            .and_then(|a| a.checked_mul(u32::from(tektomancer_core::AREA_CELLS)))
            .ok_or_else(|| outside_area(ax, ay))
    };
    Ok(Origin {
        gx: o(ax)?,
        gy: o(ay)?,
    })
}

async fn area_rivers(State(state): Shared, path: Segments) -> ServerResult<Json<AreaRivers>> {
    let (ax, ay) = area_coords(path)?;
    blocking(state, move |s| {
        let (area, at) = (s.query.area(ax, ay)?, origin(ax, ay)?);
        Ok(AreaRivers {
            contract_version: CONTRACT_VERSION,
            ax,
            ay,
            rivers: area.rivers().iter().map(|r| dto::river(r, at)).collect(),
        })
    })
    .await
    .map(Json)
}

async fn area_lakes(State(state): Shared, path: Segments) -> ServerResult<Json<AreaLakes>> {
    let (ax, ay) = area_coords(path)?;
    blocking(state, move |s| {
        let (area, at) = (s.query.area(ax, ay)?, origin(ax, ay)?);
        Ok(AreaLakes {
            contract_version: CONTRACT_VERSION,
            ax,
            ay,
            lakes: area.lakes().iter().map(|l| dto::lake(l, at)).collect(),
        })
    })
    .await
    .map(Json)
}

async fn point(State(state): Shared, query: Params) -> ServerResult<Json<PointSample>> {
    let q = params(query)?;
    let get = |name: &str| -> ServerResult<f64> {
        value(&q, name)?
            .ok_or_else(|| ServerError::BadRequest(format!("missing query parameter {name}")))
    };
    let (x_m, y_m) = (get("x_m")?, get("y_m")?);
    blocking(state, move |s| s.query.sample_point(x_m, y_m))
        .await
        .map(Json)
}
