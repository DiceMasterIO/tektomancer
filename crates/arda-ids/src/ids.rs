//! u64 id newtypes (`vocabulary.md` "Ids (I5)"; `logic/16` §api-conventions).
//!
//! Every id is a plain `u64` inside, and travels on the wire as a decimal
//! JSON **string** (`"12"`; [`crate::u64_str`]). Deserialisation also accepts
//! a non-negative JSON integer.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

macro_rules! u64_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(
            Debug,
            Clone,
            Copy,
            PartialEq,
            Eq,
            PartialOrd,
            Ord,
            Hash,
            Default,
            Serialize,
            Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(#[serde(with = "crate::u64_str")] pub u64);

        impl $name {
            /// The raw value.
            #[must_use]
            pub const fn get(self) -> u64 {
                self.0
            }
        }

        impl From<u64> for $name {
            fn from(v: u64) -> Self {
                Self(v)
            }
        }

        impl From<$name> for u64 {
            fn from(id: $name) -> Self {
                id.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }

        impl FromStr for $name {
            type Err = std::num::ParseIntError;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                s.parse().map(Self)
            }
        }

        #[cfg(feature = "schema")]
        impl schemars::JsonSchema for $name {
            fn schema_name() -> std::borrow::Cow<'static, str> {
                stringify!($name).into()
            }

            fn schema_id() -> std::borrow::Cow<'static, str> {
                concat!(module_path!(), "::", stringify!($name)).into()
            }

            fn inline_schema() -> bool {
                true
            }

            /// Always written as a decimal string (I5).
            fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
                schemars::json_schema!({
                    "type": "string",
                    "pattern": "^[0-9]+$",
                })
            }
        }
    };
}

u64_id!(
    /// A settlement, unique within a world.
    SettlementId
);
u64_id!(
    /// A realm, unique within a world.
    RealmId
);
u64_id!(
    /// A building, unique within its settlement.
    BuildingId
);
u64_id!(
    /// A person, unique within a world. See [`NpcId::from_parts`].
    NpcId
);

impl BuildingId {
    /// The top bit, set on every [`BuildingId::rural`] id and on no town
    /// plan's (those count from 1 within their settlement).
    pub const RURAL: u64 = 1 << 63;

    /// The id of a building outside every town plan (a farmstead's house
    /// or barn, a mill, a toll house or waystation), whose north-west
    /// square is global `(gx, gy)`: [`crate::subseed`] with domain
    /// `"rural-building"`, top bit set. Two buildings never share that
    /// square, so the id is unique within a world (goal 45; review
    /// 3.5-12) and every window that draws the building names it alike.
    #[must_use]
    pub fn rural(gx: i64, gy: i64) -> Self {
        let word = |v: i64| u64::from_le_bytes(v.to_le_bytes());
        Self(crate::subseed(0, "rural-building", &[word(gx), word(gy)]) | Self::RURAL)
    }

    /// Whether this is a [`BuildingId::rural`] id.
    #[must_use]
    pub const fn is_rural(self) -> bool {
        self.0 & Self::RURAL != 0
    }
}

impl NpcId {
    /// The id of the `index`-th resident of `building` in `settlement`:
    /// [`crate::subseed`] with the settlement id as seed, domain `"npc-id"`
    /// and arguments `[building, index]`. Settlement ids are unique within a
    /// world, so the id is too (up to a 2^-64 collision, which generators
    /// must refuse rather than resolve).
    #[must_use]
    pub fn from_parts(settlement: SettlementId, building: BuildingId, index: u32) -> Self {
        Self(crate::subseed(
            settlement.0,
            "npc-id",
            &[building.0, u64::from(index)],
        ))
    }
}
