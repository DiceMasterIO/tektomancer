//! Land-use codes (`logic/08` §landuse).

use crate::keys::keyed;
use serde::{Deserialize, Serialize};

/// The canonical land-use class stored in `society/landuse.bin` as a u8.
/// Codes 0–7 are logic/08 §landuse; `tektomancer-settle` also stores meadow (8),
/// fallow (9) and farmstead (10), which the fields layer draws directly
/// (adapter A17). Wild ground is `None`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum LandUse {
    /// Untouched; prior cover stands.
    #[default]
    None = 0,
    /// Built-up footprint.
    Built = 1,
    /// Ploughed fields (`arable` is accepted on input).
    #[serde(alias = "arable")]
    Field = 2,
    /// Pasture.
    Pasture = 3,
    /// Orchard (counts as farmland).
    Orchard = 4,
    /// Managed woodland kept on slopes.
    Woodland = 5,
    /// A water-mill site.
    Mill = 6,
    /// A mine or quarry head (`mine_quarry` is accepted on input).
    #[serde(alias = "mine_quarry")]
    Mine = 7,
    /// Hay meadow.
    Meadow = 8,
    /// Resting ploughland.
    Fallow = 9,
    /// A farmstead: farmhouse, barn and yard.
    Farmstead = 10,
}

keyed!(LandUse {
    None = "none",
    Built = "built",
    Field = "field",
    Pasture = "pasture",
    Orchard = "orchard",
    Woodland = "woodland",
    Mill = "mill",
    Mine = "mine",
    Meadow = "meadow",
    Fallow = "fallow",
    Farmstead = "farmstead",
});

impl LandUse {
    /// The stored code.
    #[must_use]
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// Decodes a stored code.
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        // `ALL` lists the values in code order.
        if (code as usize) < Self::ALL.len() {
            Some(Self::ALL[code as usize])
        } else {
            None
        }
    }

    /// Whether the class is ploughed farmland (fields, fallow, orchards).
    #[must_use]
    pub const fn is_farmland(self) -> bool {
        matches!(self, Self::Field | Self::Orchard | Self::Fallow)
    }
}
