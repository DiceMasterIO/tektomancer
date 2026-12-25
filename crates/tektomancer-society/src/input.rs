//! Input records. They mirror `tektomancer-settle`'s `society/settlements.json`,
//! `roads.json` and `realms.json` field for field (goal 04 step 8), so a world
//! written by that stage deserialises here unchanged. The enums are the
//! shared ones of `tektomancer-ids`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub use tektomancer_ids::{RoadClass, SettlementFunction as Function, Tier};

/// One settlement record (`settlements.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settlement {
    /// Stable identifier.
    #[serde(with = "tektomancer_ids::u64_str")]
    pub id: u64,
    /// Display name.
    pub name: String,
    /// Size class.
    pub tier: Tier,
    /// Inhabitants.
    pub population: u32,
    /// Economic functions.
    pub functions: Vec<Function>,
    /// Overall wealth, 0–255.
    pub wealth: u8,
    /// Culture key.
    pub culture: String,
    /// Owning realm.
    #[serde(with = "tektomancer_ids::u64_str")]
    pub realm_id: u64,
    /// Biome key, snake_case as tektomancer-settle writes it (`temperate_forest`);
    /// it must be a key of `data/goods.json` `biomes`.
    pub biome: String,
    /// On a sea coast.
    pub coastal: bool,
    /// On a river.
    pub riverine: bool,
    /// Centre, metres east of the world's west edge.
    pub x_m: i64,
    /// Centre, metres south of the world's north edge.
    pub y_m: i64,
    /// Centre cell column.
    #[serde(default)]
    pub cell_x: u32,
    /// Centre cell row.
    #[serde(default)]
    pub cell_y: u32,
    /// Ground height at the centre, metres.
    #[serde(default)]
    pub height_m: i32,
    /// Rank among towns and cities (1 = largest); 0 otherwise.
    #[serde(default)]
    pub rank: u32,
    /// Site tags (`ford`, `harbour`, `ore`, `river`, …).
    #[serde(default)]
    pub site_tags: Vec<String>,
    /// One-line site history hook from the settlement stage.
    #[serde(default)]
    pub history: String,
    /// Estimated building mix: building-function key → count.
    #[serde(default)]
    pub buildings: BTreeMap<String, u32>,
}

impl Settlement {
    /// Whether the settlement has `f`.
    #[must_use]
    pub fn has(&self, f: Function) -> bool {
        self.functions.contains(&f)
    }

    /// Whether the settlement carries site tag `tag`.
    #[must_use]
    pub fn tagged(&self, tag: &str) -> bool {
        self.site_tags.iter().any(|t| t == tag)
    }
}

/// One road object (`roads.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Road {
    /// Stable id (a u64 as a JSON string, I5; numbers are accepted).
    #[serde(with = "tektomancer_ids::u64_str")]
    pub id: u64,
    /// Class.
    pub class: RoadClass,
    /// Settlement the route starts at.
    #[serde(with = "tektomancer_ids::u64_str")]
    pub from: u64,
    /// Settlement the route ends at, if any.
    #[serde(default, with = "tektomancer_ids::u64_str::opt")]
    pub to: Option<u64>,
    /// Map edge the route leaves through, if any.
    #[serde(default)]
    pub to_edge: Option<String>,
    /// Route length, metres.
    pub length_m: u64,
    /// Straight-line distance between the ends, metres.
    #[serde(default)]
    pub straight_m: u64,
    /// Length of the new cells this road added, metres.
    #[serde(default)]
    pub new_m: u64,
    /// New stretches as polylines of `[x_m, y_m]` points.
    #[serde(default)]
    pub segments: Vec<Vec<[i64; 2]>>,
}

/// One realm (`realms.json`, `logic/06` "State transitions").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Realm {
    /// Stable id (settlements' `realm_id`).
    #[serde(with = "tektomancer_ids::u64_str")]
    pub id: u64,
    /// Realm name.
    pub name: String,
    /// Seat settlement id.
    #[serde(with = "tektomancer_ids::u64_str")]
    pub seat: u64,
    /// Member settlement ids (optional; derived from `realm_id` when empty).
    /// `tektomancer-settle` writes them as `settlements`; when present they must
    /// agree with the members' `realm_id` (review round 2, #27).
    #[serde(default, alias = "settlements", with = "tektomancer_ids::u64_str::vec")]
    pub members: Vec<u64>,
}

/// An explicit building (vocabulary.md I5–I7): `function` is a plain
/// snake_case key; a workshop's craft is the free tag `craft:<name>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildingSpec {
    /// Building id, unique within the settlement.
    #[serde(with = "tektomancer_ids::u64_str")]
    pub id: u64,
    /// Owning settlement.
    #[serde(with = "tektomancer_ids::u64_str")]
    pub settlement_id: u64,
    /// Building-function key (`inn`, `keep`, `workshop`, …).
    pub function: String,
    /// Free tags, e.g. `craft:weaver`.
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Everything society is built from.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorldSettlements {
    /// Format version of the settlement stage's files.
    #[serde(default)]
    pub format_version: u32,
    /// All settlements.
    pub settlements: Vec<Settlement>,
    /// All roads.
    #[serde(default)]
    pub roads: Vec<Road>,
    /// All realms.
    #[serde(default)]
    pub realms: Vec<Realm>,
    /// Explicit buildings; settlements without any get buildings derived
    /// from their mix (see `buildings.rs`).
    #[serde(default)]
    pub buildings: Vec<BuildingSpec>,
}
