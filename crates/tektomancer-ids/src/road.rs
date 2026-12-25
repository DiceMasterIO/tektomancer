//! Road classes and crossings (`vocabulary.md` I3/I4; `logic/08` §roads).

use crate::keys::keyed;
use serde::{Deserialize, Serialize};

/// The canonical road class. Codes match the world's stored `RoadClass`
/// (`tektomancer-core`), with `footpath` appended as code 4.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum RoadClass {
    /// No road.
    #[default]
    None = 0,
    /// Cart track.
    Track = 1,
    /// Maintained road.
    Road = 2,
    /// Trunk highway.
    Highway = 3,
    /// Footpath.
    Footpath = 4,
}

keyed!(RoadClass {
    None = "none",
    Track = "track",
    Road = "road",
    Highway = "highway",
    Footpath = "footpath",
});

impl RoadClass {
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

    /// Importance, lowest first: none 0, footpath 1, track 2, road 3,
    /// highway 4. Compare classes by this, never by the code.
    #[must_use]
    pub const fn rank(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Footpath => 1,
            Self::Track => 2,
            Self::Road => 3,
            Self::Highway => 4,
        }
    }

    /// The real road classes, most important first.
    pub const ROADS: [Self; 4] = [Self::Highway, Self::Road, Self::Track, Self::Footpath];

    /// The more important of a stored code and this class, as a code.
    #[must_use]
    pub const fn max_code(self, code: u8) -> u8 {
        match Self::from_code(code) {
            Some(old) if old.rank() >= self.rank() => code,
            _ => self.code(),
        }
    }

    /// Steepest sustained grade, percent, before the class needs switchbacks
    /// (goal 37).
    #[must_use]
    pub const fn max_grade_pct(self) -> u8 {
        match self {
            Self::Highway => 8,
            Self::Road => 10,
            Self::Track => 14,
            Self::Footpath | Self::None => 25,
        }
    }

    /// Carriageway width in 5-ft squares (`vocabulary.md` I4).
    #[must_use]
    pub const fn width_squares(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Footpath => 1,
            Self::Track => 2,
            Self::Road => 4,
            Self::Highway => 5,
        }
    }
}

/// How a road gets over water.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrossingKind {
    /// A bridge.
    Bridge,
    /// A ford.
    Ford,
    /// A ferry.
    Ferry,
}
