//! `GET /v1/sites…` (logic/18 §site-serve): the listing, one site, and a
//! site's levels as body, image and scene.

use super::dto::{SiteDto, SiteLink, SiteList, SiteTrap, SITE_FORMAT};
use super::{LevelRef, Site};
use crate::error::{ServerError, ServerResult};
use crate::routes::{bbox, blocking, params, parse, segments, Params, Segments};
use crate::tactical::dungeon::{paint, scene_of};
use crate::tactical::routes::{image_options, log, Reply};
use crate::tactical::Hit;
use crate::AppState;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;
use tektomancer_dungeon::{site, traps, Dungeon, Kind, Params as LevelParams};

type Shared = State<Arc<AppState>>;

fn find(state: &AppState, id: &str) -> ServerResult<Site> {
    id.parse::<super::SiteId>()
        .ok()
        .and_then(|id| state.sites.get(id))
        .cloned()
        .ok_or_else(|| ServerError::NotFound(format!("no site {id:?}")))
}

/// The index of level `n` (1-based) of `site`.
fn level_index(site: &Site, n: u32) -> ServerResult<usize> {
    n.checked_sub(1)
        .map(|i| i as usize)
        .filter(|i| *i < site.levels.len())
        .ok_or_else(|| ServerError::NotFound(format!("site {} has no level {n}", site.id)))
}

/// Generates a level of a site of `kind`.
fn generate(kind: Kind, l: &LevelRef) -> ServerResult<Dungeon> {
    tektomancer_dungeon::generate(&LevelParams {
        seed: l.seed,
        kind,
        width: l.width,
        height: l.height,
    })
    .map_err(|e| ServerError::Internal(e.to_string()))
}

/// `GET /sites[?bbox=x0,y0,x1,y1&kind=dungeon|cave]`.
pub(crate) async fn list(
    State(state): Shared,
    headers: HeaderMap,
    query: Params,
) -> ServerResult<Response> {
    let start = Instant::now();
    let q = params(query)?;
    let reply = Reply::of_request(&state, start, "sites", &[], &q);
    if let Some(r) = reply.not_modified(&headers) {
        return Ok(r);
    }
    let kind = q
        .get("kind")
        .map(|k| {
            Kind::parse(k).map_err(|_| {
                ServerError::BadRequest(format!("kind must be dungeon or cave, not {k:?}"))
            })
        })
        .transpose()?;
    let bbox = bbox(&q)?;
    // Micrometres, so the box test is exact: a square is 1.5625 m.
    let inside = |s: &Site| {
        bbox.is_none_or(|[x0, y0, x1, y1]| {
            let [gsx, gsy] = s.entrance_gs();
            let (x, y) = (
                gsx * tektomancer_core::SQUARE_SIZE_UM,
                gsy * tektomancer_core::SQUARE_SIZE_UM,
            );
            let um = 1_000_000_i64;
            (x0.saturating_mul(um)..=x1.saturating_mul(um)).contains(&x)
                && (y0.saturating_mul(um)..=y1.saturating_mul(um)).contains(&y)
        })
    };
    let sites = state
        .sites
        .all()
        .iter()
        .filter(|s| kind.is_none_or(|k| s.kind == k) && inside(s))
        .map(SiteDto::from)
        .collect();
    Ok(reply.body(Json(SiteList {
        format_version: SITE_FORMAT,
        sites,
    })))
}

/// `GET /sites/{id}`.
pub(crate) async fn one(
    State(state): Shared,
    headers: HeaderMap,
    path: Segments,
) -> ServerResult<Response> {
    let start = Instant::now();
    let p = segments(path, 1)?;
    let reply = Reply::new(state.tactical.etags().of("site", &[&p[0]]), start);
    if let Some(r) = reply.not_modified(&headers) {
        return Ok(r);
    }
    Ok(reply.body(Json(SiteDto::from(&find(&state, &p[0])?))))
}

/// The level body: the domain level as `/tactical/dungeon` serialises it,
/// so the inner bytes agree ([`super::dto::SiteLevel`] is its mirror).
#[derive(Serialize)]
struct LevelBody<'a> {
    site_id: String,
    level: u32,
    danger_tier: u8,
    dungeon: &'a Dungeon,
    links: Vec<SiteLink>,
    traps: Vec<SiteTrap>,
}

/// `GET /sites/{id}/levels/{n}` and `{n}.png[?ppsq=&grid=]`.
pub(crate) async fn level_or_png(
    State(state): Shared,
    headers: HeaderMap,
    path: Segments,
    query: Params,
) -> ServerResult<Response> {
    let p = segments(path, 2)?;
    let q = params(query)?;
    match p[1].strip_suffix(".png") {
        Some(n) => level_png(state, &headers, &p[0], n, &q).await,
        None => level(state, &headers, &p[0], &p[1]).await,
    }
}

async fn level(
    state: Arc<AppState>,
    headers: &HeaderMap,
    id: &str,
    n: &str,
) -> ServerResult<Response> {
    let start = Instant::now();
    let reply = Reply::new(state.tactical.etags().of("site.level", &[&id, &n]), start);
    if let Some(r) = reply.not_modified(headers) {
        return Ok(r);
    }
    let n: u32 = parse("level", n)?;
    let site = find(&state, id)?;
    let detail = format!("{} level {n}", site.id);
    let at = level_index(&site, n)?;
    let body = blocking(state, move |s| {
        // The chain needs every level's exits (logic/18 §site-links).
        let levels: Vec<Dungeon> = site
            .levels
            .iter()
            .map(|l| generate(site.kind, l))
            .collect::<ServerResult<_>>()?;
        let (t, d) = (&s.tactical, &levels[at]);
        let scene = scene_of(t.world_seed(), t.library(), d)?;
        Ok(Json(LevelBody {
            site_id: site.id.to_string(),
            level: n,
            danger_tier: site.levels[at].danger_tier,
            dungeon: d,
            links: site::links(&levels)[at]
                .iter()
                .map(SiteLink::from)
                .collect(),
            traps: traps::place(d, &scene, d.params.seed)
                .iter()
                .map(SiteTrap::from)
                .collect(),
        })
        .into_response())
    })
    .await?;
    log("site_level", &detail, Hit::Miss, 0, start);
    Ok(reply.body(body))
}

async fn level_png(
    state: Arc<AppState>,
    headers: &HeaderMap,
    id: &str,
    n: &str,
    q: &BTreeMap<String, String>,
) -> ServerResult<Response> {
    let start = Instant::now();
    let path = [id.to_owned(), n.to_owned()];
    let reply = Reply::of_request(&state, start, "site.level.png", &path, q);
    if let Some(r) = reply.not_modified(headers) {
        return Ok(r);
    }
    let options = image_options(q)?;
    let n: u32 = parse("level", n)?;
    let site = find(&state, id)?;
    let at = level_index(&site, n)?;
    paint(state, reply, "site_level_png", options, move |_| {
        let layout = generate(site.kind, &site.levels[at])?.layout;
        // logic/18 §site-image: the deepest stairs down lead nowhere.
        Ok(if at + 1 == site.levels.len() {
            site::sealed(&layout)
        } else {
            layout
        })
    })
    .await
}

/// `GET /sites/{id}/levels/{n}/scene`.
pub(crate) async fn scene(
    State(state): Shared,
    headers: HeaderMap,
    path: Segments,
) -> ServerResult<Response> {
    let start = Instant::now();
    let p = segments(path, 2)?;
    let etags = state.tactical.etags();
    let reply = Reply::new(etags.of("site.level.scene", &[&p[0], &p[1]]), start);
    if let Some(r) = reply.not_modified(&headers) {
        return Ok(r);
    }
    let n: u32 = parse("level", &p[1])?;
    let site = find(&state, &p[0])?;
    let at = level_index(&site, n)?;
    let scene = blocking(state, move |s| {
        let t = &s.tactical;
        let d = generate(site.kind, &site.levels[at])?;
        scene_of(t.world_seed(), t.library(), &d)
    })
    .await?;
    log("site_level_scene", &scene.name, Hit::Miss, 0, start);
    Ok(reply.body(Json(scene)))
}
