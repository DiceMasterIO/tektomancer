//! Settlement and world-NPC routes over `<world>/society/` (logic/16
//! §api-society; goals 52–57, 69):
//!
//! - `GET /v1/settlements[?tier=&realm=]`: the settlement records;
//! - `GET /v1/settlements/{id}`: the record and its society (history,
//!   economy, factions, offices, hooks);
//! - `GET /v1/settlements/{id}/plan`: its `tektomancer-town` plan;
//! - `GET /v1/settlements/{id}/npcs`: its stored notables.
//!
//! People (`/v1/npc/{id}`, `/v1/npcs`, `/v1/buildings/{building}/…`) are served by
//! [`crate::npcs`]. Only notables are stored (goal 56); a world without
//! `society/` answers 404 `not_found` on every route here.

use crate::error::{ServerError, ServerResult};
use crate::routes::{blocking, params, parse, segments, Params, Segments};
use crate::sheet_map::NpcAt;
use crate::AppState;
use axum::extract::State;
use axum::response::Response;
use axum::Json;
use serde_json::{json, Value};
use std::sync::Arc;
use tektomancer_people::{PeopleError, World};

type Shared = State<Arc<AppState>>;

/// Most records one listing returns.
pub const MAX_LISTED: usize = 20_000;

pub(crate) fn people(state: &AppState) -> ServerResult<&World> {
    state.people.as_deref().ok_or_else(|| {
        ServerError::NotFound(
            "this world has no society/ directory; run `tektomancer settle` and `tektomancer society build`"
                .into(),
        )
    })
}

pub(crate) fn people_error(e: PeopleError) -> ServerError {
    match e {
        PeopleError::UnknownSettlement(id) => ServerError::NotFound(format!("no settlement {id}")),
        // The generator's refusals keep their own status (a cached
        // generator reports them through tektomancer-people, review 3.3-10).
        PeopleError::Npc(e) => ServerError::Npc(e),
        other => ServerError::Internal(other.to_string()),
    }
}

/// The `{id}` of a `/settlements/{id}…` path.
fn settlement_id(path: Segments) -> ServerResult<u64> {
    parse("settlement id", &segments(path, 1)?[0])
}

/// `GET /v1/settlements`.
pub(crate) async fn list(State(state): Shared, query: Params) -> ServerResult<Json<Value>> {
    let q = params(query)?;
    blocking(state, move |s| {
        let w = people(s)?;
        let (tier, realm) = (q.get("tier"), q.get("realm"));
        let records: Vec<&Value> = w
            .files
            .records
            .iter()
            .filter(|r| tier.is_none_or(|t| r["tier"] == *t))
            .filter(|r| realm.is_none_or(|t| r["realm_id"] == *t))
            .take(MAX_LISTED)
            .collect();
        Ok(json!({ "format_version": crate::schema::SETTLEMENT_FORMAT, "settlements": records }))
    })
    .await
    .map(Json)
}

/// `GET /v1/settlements/{id}` and its `/plan` and `/npcs`.
pub(crate) async fn one(State(state): Shared, path: Segments) -> ServerResult<Json<Value>> {
    let id = settlement_id(path)?;
    blocking(state, move |s| {
        let w = people(s)?;
        let (_, record) = w.files.settlement(id).map_err(people_error)?;
        let society = w
            .society
            .as_ref()
            .and_then(|soc| soc.settlements.iter().find(|x| x.id == id));
        Ok(json!({ "record": record, "society": society }))
    })
    .await
    .map(Json)
}

/// `GET /v1/settlements/{id}/plan`.
pub(crate) async fn plan(State(state): Shared, path: Segments) -> ServerResult<Json<Value>> {
    let id = settlement_id(path)?;
    blocking(state, move |s| {
        let w = people(s)?;
        let plan = w.plan(id).map_err(people_error)?;
        let plan = plan
            .as_ref()
            .as_ref()
            .ok_or_else(|| ServerError::NotFound(format!("settlement {id} has no town plan")))?;
        serde_json::to_value(plan).map_err(|e| ServerError::Internal(e.to_string()))
    })
    .await
    .map(Json)
}

/// `GET /v1/settlements/{id}/npcs`: the stored notables.
pub(crate) async fn npcs(State(state): Shared, path: Segments) -> ServerResult<Response> {
    let id = settlement_id(path)?;
    blocking(state, move |s| {
        let w = people(s)?;
        w.files.settlement(id).map_err(people_error)?;
        // A stale plan or an unreadable notables line is an error, not an
        // empty list (review 3.3-5, 3.3-10).
        let npcs = w.try_notables_of(id).map_err(people_error)?;
        let body = json!({ "settlement_id": id.to_string(), "npcs": npcs });
        s.npc_response(&body, NpcAt::List("/npcs", None))
    })
    .await
}
