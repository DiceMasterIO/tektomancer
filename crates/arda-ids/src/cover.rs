//! Cover degrees (`vocabulary.md` I16; `logic/12` §scene-cover).

use crate::keys::keyed;
use serde::{Deserialize, Serialize};

/// SRD 5.1 cover. `full` is accepted on input as an alias of `total`;
/// output always writes `total`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Cover {
    /// No cover.
    #[default]
    None,
    /// Half cover (+2 AC and Dexterity saves).
    Half,
    /// Three-quarters cover (+5 AC and Dexterity saves).
    ThreeQuarters,
    /// Total cover: cannot be targeted directly.
    #[serde(alias = "full")]
    Total,
}

keyed!(Cover {
    None = "none",
    Half = "half",
    ThreeQuarters = "three_quarters",
    Total = "total",
});
