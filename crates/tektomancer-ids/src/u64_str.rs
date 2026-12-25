//! `u64` ids and seeds as decimal JSON strings, for `#[serde(with = "…")]`
//! (`vocabulary.md` I5, I17): JavaScript readers lose digits above 2^53.
//!
//! The module itself adapts a plain `u64`; [`opt`], [`mod@vec`] and [`pair`]
//! adapt `Option<u64>`, `Vec<u64>` and `[u64; 2]`. Reading also accepts a
//! non-negative JSON integer, so files written before the switch still load.

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// Writes a decimal string.
///
/// # Errors
/// Serializer failure.
#[allow(clippy::trivially_copy_pass_by_ref)] // serde's `with` signature
pub fn serialize<S: Serializer>(v: &u64, s: S) -> Result<S::Ok, S::Error> {
    s.collect_str(v)
}

/// Reads a decimal string or a non-negative integer.
///
/// # Errors
/// Anything that is not a `u64`.
pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    d.deserialize_any(U64Visitor)
}

struct U64Visitor;

impl Visitor<'_> for U64Visitor {
    type Value = u64;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a u64 id as a decimal string or a non-negative integer")
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<u64, E> {
        v.parse()
            .map_err(|_| E::invalid_value(de::Unexpected::Str(v), &self))
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<u64, E> {
        Ok(v)
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<u64, E> {
        u64::try_from(v).map_err(|_| E::invalid_value(de::Unexpected::Signed(v), &self))
    }
}

/// One `u64` inside a container.
#[derive(Serialize, Deserialize)]
#[serde(transparent)]
struct Item(#[serde(with = "crate::u64_str")] u64);

/// `Option<u64>` as a decimal string or null.
pub mod opt {
    use super::{Deserialize, Deserializer, Item, Serialize, Serializer};

    /// Writes a decimal string or null.
    ///
    /// # Errors
    /// Serializer failure.
    #[allow(clippy::ref_option)] // serde's `with` signature
    pub fn serialize<S: Serializer>(v: &Option<u64>, s: S) -> Result<S::Ok, S::Error> {
        v.map(Item).serialize(s)
    }

    /// Reads a decimal string, a non-negative integer or null.
    ///
    /// # Errors
    /// Anything else.
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
        Ok(Option::<Item>::deserialize(d)?.map(|x| x.0))
    }
}

/// `Vec<u64>` as an array of decimal strings.
pub mod vec {
    use super::{Deserialize, Deserializer, Item, Serializer};

    /// Writes an array of decimal strings.
    ///
    /// # Errors
    /// Serializer failure.
    pub fn serialize<S: Serializer>(v: &[u64], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(v.iter().map(|&x| Item(x)))
    }

    /// Reads an array of decimal strings or non-negative integers.
    ///
    /// # Errors
    /// Anything else.
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u64>, D::Error> {
        Ok(Vec::<Item>::deserialize(d)?
            .into_iter()
            .map(|x| x.0)
            .collect())
    }
}

/// `[u64; 2]` as an array of two decimal strings.
pub mod pair {
    pub use super::vec::serialize;
    use super::{Deserialize, Deserializer, Item};

    /// Reads two decimal strings or non-negative integers.
    ///
    /// # Errors
    /// Anything else.
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u64; 2], D::Error> {
        Ok(<[Item; 2]>::deserialize(d)?.map(|x| x.0))
    }
}
