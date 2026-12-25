//! `tektomancer-npc` `BuildingSpec`-compatible records, one per plan building, so
//! the NPC generator can populate the town directly (goals 45, 52, 55).
//!
//! Capacity and workplace slots are the function's own; barns and jetties
//! (ancillary) house and employ nobody.

use super::types::{BuildingId, TownPlan};
use crate::function::BuildingFunction as F;
use crate::site::SettlementId;
use serde::{Deserialize, Serialize};

/// One building as `tektomancer-npc` reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildingSpec {
    /// Building id (same as the plan and the tactical sidecar).
    pub id: BuildingId,
    /// Owning settlement.
    pub settlement_id: SettlementId,
    /// Function, a plain snake_case key.
    pub function: F,
    /// How many people can live here.
    pub capacity: u16,
    /// How many people work here, master included.
    pub workplace_slots: u16,
    /// Building wealth, 0–255.
    pub wealth: u8,
    /// Free `key:value` tags (`craft:*` on workshops).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

/// Every building of the plan as a `BuildingSpec`.
#[must_use]
pub fn specs(plan: &TownPlan) -> Vec<BuildingSpec> {
    plan.buildings
        .iter()
        .map(|b| {
            let shared = tektomancer_ids::BuildingFunction::from(b.function);
            let (capacity, workplace_slots) = if b.ancillary {
                (0, 0)
            } else {
                (shared.residents(), shared.workplaces())
            };
            BuildingSpec {
                id: b.id,
                settlement_id: plan.site,
                function: b.function,
                capacity,
                workplace_slots,
                wealth: b.wealth,
                tags: b.tags.clone(),
            }
        })
        .collect()
}
