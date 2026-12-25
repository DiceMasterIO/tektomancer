//! The closed settlement biome list (`logic/08` settlement record, I22).
//!
//! Mirrors `tektomancer-settle`'s `model::Biome` value for value, so a settlement
//! record's `biome` deserialises into `tektomancer-npc`'s profile unchanged.

use crate::keys::keyed;
use serde::{Deserialize, Serialize};

/// The biome a settlement reports, serialised snake_case.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Biome {
    /// Open temperate lowland: farmland and grass (the default).
    #[default]
    Temperate,
    /// Warm temperate lowland, 15 °C mean or more.
    WarmTemperate,
    /// Broadleaf or mixed forest.
    TemperateForest,
    /// Cold conifer forest, under 6 °C mean.
    BorealForest,
    /// Hills and mountains, 5 °C mean or more.
    Highland,
    /// Mountains under 5 °C mean.
    Alpine,
    /// Beside marsh or fen.
    Wetland,
    /// Dry grassland.
    Steppe,
    /// On the sea coast.
    Coastal,
}

keyed!(Biome {
    Temperate = "temperate",
    WarmTemperate = "warm_temperate",
    TemperateForest = "temperate_forest",
    BorealForest = "boreal_forest",
    Highland = "highland",
    Alpine = "alpine",
    Wetland = "wetland",
    Steppe = "steppe",
    Coastal = "coastal",
});

impl Biome {
    /// The namespaced catalogue tag, `biome:<key>` (vocabulary I8).
    #[must_use]
    pub fn tag(self) -> String {
        format!("biome:{}", self.key())
    }
}
