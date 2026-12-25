//! Bodies of the world-people queries (goal 57; logic/16 §api-routes
//! `NpcPage`). [`NpcPage`] and [`NpcEntry`] are the TypeScript mirrors;
//! handlers serialise [`PageOut`], which borrows the domain `tektomancer_npc::Npc`
//! and writes the same JSON (`tests/it/schemas.rs`).

use crate::npc_dto;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Version of the [`NpcPage`] body.
pub const NPC_PAGE_FORMAT: u32 = 1;

/// One person of a query page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NpcEntry {
    /// `"<settlement>.<building>.<index>"`: resolves with `GET /v1/npc/{ref}`,
    /// commoners included.
    pub npc_ref: String,
    /// The settlement, a decimal string.
    pub settlement_id: String,
    /// Whether the person is a stored notable.
    pub notable: bool,
    /// The person with their SRD 5.1 sheet.
    pub npc: npc_dto::Npc,
}

/// A page of people (TS `NpcPage`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NpcPage {
    /// [`NPC_PAGE_FORMAT`].
    pub format_version: u32,
    /// The matches, in settlement-id then skeleton order (home building id,
    /// then resident index).
    pub npcs: Vec<NpcEntry>,
    /// Pass as `?cursor=` for the next page; `null` on the last one.
    pub next_cursor: Option<String>,
    /// Settlements whose skeletons this page scanned (bounded per page).
    pub scanned_settlements: u32,
}

/// Wire form of [`NpcEntry`] over the domain record.
#[derive(Debug, Clone, Serialize)]
pub struct EntryOut {
    /// See [`NpcEntry::npc_ref`].
    pub npc_ref: String,
    /// See [`NpcEntry::settlement_id`].
    pub settlement_id: String,
    /// See [`NpcEntry::notable`].
    pub notable: bool,
    /// The domain record.
    pub npc: tektomancer_npc::Npc,
}

/// Wire form of [`NpcPage`] over the domain records.
#[derive(Debug, Clone, Serialize)]
pub struct PageOut {
    /// See [`NpcPage::format_version`].
    pub format_version: u32,
    /// See [`NpcPage::npcs`].
    pub npcs: Vec<EntryOut>,
    /// See [`NpcPage::next_cursor`].
    pub next_cursor: Option<String>,
    /// See [`NpcPage::scanned_settlements`].
    pub scanned_settlements: u32,
}
