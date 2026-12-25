//! Settlement vocabulary: the size class and the economic functions
//! (`logic/06` step 4; `logic/08` settlement record).
//!
//! `tektomancer-settle` writes both on every record of `society/settlements.json`;
//! the NPC, society, town and fields layers read them back.

use crate::keys::keyed;
use serde::{Deserialize, Serialize};

/// Settlement size class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
// The published record schemas freeze this description (versioning.md).
#[cfg_attr(
    feature = "schema",
    derive(schemars::JsonSchema),
    schemars(description = "Settlement size class (`tektomancer-npc` `Tier`).")
)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// A handful of farms, 12–80 people.
    Hamlet,
    /// A village of a few hundred.
    Village,
    /// A town, 1,000–8,000 people.
    Town,
    /// A city, 8,000 people or more.
    City,
}

/// Smallest city population.
pub const CITY_MIN: u32 = 8000;

keyed!(Tier {
    Hamlet = "hamlet",
    Village = "village",
    Town = "town",
    City = "city",
});

impl Tier {
    /// Tier for a population (towns and cities come from the rank-size list).
    #[must_use]
    pub const fn of_town(population: u32) -> Self {
        if population >= CITY_MIN {
            Self::City
        } else {
            Self::Town
        }
    }

    /// Whether this is a town or a city.
    #[must_use]
    pub const fn is_urban(self) -> bool {
        matches!(self, Self::Town | Self::City)
    }

    /// Whether it has a wall: towns and cities do (goal 44, "walls and
    /// gates").
    #[must_use]
    pub const fn is_walled(self) -> bool {
        self.is_urban()
    }
}

/// What a settlement lives on. A settlement usually has several.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
// The published record schemas freeze this name and description (versioning.md).
#[cfg_attr(
    feature = "schema",
    derive(schemars::JsonSchema),
    schemars(
        rename = "Function",
        description = "What a settlement lives on (`tektomancer-npc` `SettlementFunction`)."
    )
)]
#[serde(rename_all = "snake_case")]
pub enum SettlementFunction {
    /// Arable fields.
    Farming,
    /// Herds and flocks.
    Pastoral,
    /// Inshore or river fishing.
    Fishing,
    /// A harbour with sea or river trade.
    Port,
    /// A regular market.
    Market,
    /// Mines or quarries.
    Mining,
    /// Forestry and charcoal.
    Logging,
    /// Workshops and guilds.
    Crafting,
    /// A garrison or castle.
    Fortress,
    /// A religious house.
    Abbey,
    /// A ford, bridge or ferry.
    Crossing,
    /// The seat of a realm.
    Capital,
}

keyed!(SettlementFunction {
    Farming = "farming",
    Pastoral = "pastoral",
    Fishing = "fishing",
    Port = "port",
    Market = "market",
    Mining = "mining",
    Logging = "logging",
    Crafting = "crafting",
    Fortress = "fortress",
    Abbey = "abbey",
    Crossing = "crossing",
    Capital = "capital",
});
