//! Building functions and workshop crafts (`vocabulary.md` "Building
//! functions" and I6/I7; `logic/10` §town-function-keys).
//!
//! The serde form is a plain snake_case string, never a tagged object. A
//! workshop's craft is not folded into the function: it travels beside it,
//! as a `craft` field or a `craft:<key>` tag ([`Craft::tag`]).

use crate::keys::keyed;
use serde::{Deserialize, Serialize};

/// What a building is for: the vocabulary list plus `market_hall`, `mine`,
/// `lumber_camp` and `school`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum BuildingFunction {
    /// A town house.
    House,
    /// A farmstead's dwelling.
    Farmhouse,
    /// A small cottage.
    Cottage,
    /// A noble manor.
    Manor,
    /// An inn with rooms.
    Inn,
    /// A drinking house.
    Tavern,
    /// A bakery.
    Bakery,
    /// A brewery.
    Brewery,
    /// A water or wind mill.
    Mill,
    /// A forge.
    Smithy,
    /// A workshop; its craft travels beside the function (see [`Craft`]).
    Workshop,
    /// A tannery.
    Tannery,
    /// An apothecary's shop.
    Apothecary,
    /// A temple.
    Temple,
    /// A wayside or village shrine.
    Shrine,
    /// A library or archive.
    Library,
    /// A merchant's warehouse.
    Warehouse,
    /// An open market place.
    Market,
    /// A market stall or shopfront.
    Stall,
    /// A quay or dock.
    Dock,
    /// A boathouse or slipway.
    Boathouse,
    /// A lord's keep or castle.
    Keep,
    /// Garrison barracks.
    Barracks,
    /// A watch house.
    Guardhouse,
    /// Stables.
    Stable,
    /// A barn.
    Barn,
    /// A street (outdoor area).
    Street,
    /// A farm yard (outdoor area).
    Farm,
    /// A covered market hall.
    MarketHall,
    /// A mine or quarry head.
    Mine,
    /// A lumber camp.
    LumberCamp,
    /// A school.
    School,
}

keyed!(BuildingFunction {
    House = "house",
    Farmhouse = "farmhouse",
    Cottage = "cottage",
    Manor = "manor",
    Inn = "inn",
    Tavern = "tavern",
    Bakery = "bakery",
    Brewery = "brewery",
    Mill = "mill",
    Smithy = "smithy",
    Workshop = "workshop",
    Tannery = "tannery",
    Apothecary = "apothecary",
    Temple = "temple",
    Shrine = "shrine",
    Library = "library",
    Warehouse = "warehouse",
    Market = "market",
    Stall = "stall",
    Dock = "dock",
    Boathouse = "boathouse",
    Keep = "keep",
    Barracks = "barracks",
    Guardhouse = "guardhouse",
    Stable = "stable",
    Barn = "barn",
    Street = "street",
    Farm = "farm",
    MarketHall = "market_hall",
    Mine = "mine",
    LumberCamp = "lumber_camp",
    School = "school",
});

impl BuildingFunction {
    /// Parses a serde key.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.key() == key)
    }

    /// People a building can house.
    #[must_use]
    pub const fn residents(self) -> u16 {
        match self {
            Self::House => 6,
            Self::Farmhouse => 7,
            Self::Inn | Self::Manor => 8,
            Self::Keep => 14,
            Self::Barracks => 20,
            Self::Cottage
            | Self::Tavern
            | Self::Temple
            | Self::Guardhouse
            | Self::Workshop
            | Self::Bakery
            | Self::Brewery
            | Self::Tannery
            | Self::Apothecary
            | Self::School => 4,
            Self::Smithy | Self::Mill => 5,
            Self::Shrine | Self::Stable | Self::Boathouse | Self::Library => 3,
            Self::Mine | Self::LumberCamp => 6,
            Self::MarketHall
            | Self::Stall
            | Self::Warehouse
            | Self::Dock
            | Self::Market
            | Self::Barn
            | Self::Street
            | Self::Farm => 0,
        }
    }

    /// People a building employs: its master plus one per worker listed in
    /// `tektomancer-npc`'s occupation table.
    #[must_use]
    pub const fn workplaces(self) -> u16 {
        match self {
            Self::Keep => 7,
            Self::Barracks => 12,
            Self::Mine => 8,
            Self::Inn | Self::Warehouse | Self::Dock | Self::Manor | Self::LumberCamp => 5,
            Self::Tavern | Self::Temple | Self::MarketHall | Self::Guardhouse | Self::Library => 4,
            Self::Smithy
            | Self::Workshop
            | Self::Stable
            | Self::Shrine
            | Self::Boathouse
            | Self::Brewery => 3,
            Self::Mill
            | Self::Stall
            | Self::Bakery
            | Self::Tannery
            | Self::Apothecary
            | Self::School => 2,
            Self::House
            | Self::Farmhouse
            | Self::Cottage
            | Self::Market
            | Self::Barn
            | Self::Street
            | Self::Farm => 0,
        }
    }

    /// The namespaced catalogue tag, `function:<key>` (vocabulary I8).
    #[must_use]
    pub fn tag(self) -> String {
        format!("function:{}", self.key())
    }
}

/// The trade practised in a [`BuildingFunction::Workshop`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Craft {
    /// Carpenter.
    Carpentry,
    /// Weaver.
    Weaving,
    /// Potter.
    Pottery,
    /// Cobbler.
    Cobbling,
    /// Mason.
    Masonry,
    /// Jeweller.
    Jewellery,
    /// Glassblower.
    Glassblowing,
    /// Leatherworker.
    Leatherwork,
    /// Woodcarver.
    Woodcarving,
    /// Tinker.
    Tinkering,
    /// Painter.
    Painting,
    /// Cartographer.
    Cartography,
}

keyed!(Craft {
    Carpentry = "carpentry",
    Weaving = "weaving",
    Pottery = "pottery",
    Cobbling = "cobbling",
    Masonry = "masonry",
    Jewellery = "jewellery",
    Glassblowing = "glassblowing",
    Leatherwork = "leatherwork",
    Woodcarving = "woodcarving",
    Tinkering = "tinkering",
    Painting = "painting",
    Cartography = "cartography",
});

impl Craft {
    /// The free catalogue tag, `craft:<key>`.
    #[must_use]
    pub fn tag(self) -> String {
        format!("craft:{}", self.key())
    }
}
