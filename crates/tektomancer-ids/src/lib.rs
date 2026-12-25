//! Shared foundations for Tektomancer's product layers (integration plan A6, I21).
//!
//! One place for the things several crates must agree on byte for byte:
//!
//! - [`mod@hash`]: the stable hash and subseed functions with a frozen
//!   derivation scheme (`logic/09` §hash; `logic/13` §npc-seed);
//! - [`ids`]: u64 id newtypes that travel as JSON strings
//!   (`vocabulary.md` "Ids (I5)"; `logic/16` §api-conventions), and
//!   [`u64_str`], the serde adapter behind them for plain `u64` fields;
//! - the canonical enums [`Biome`], [`Tier`], [`SettlementFunction`],
//!   [`RoadClass`], [`BuildingFunction`], [`Craft`], [`Cover`] and
//!   [`LandUse`] (`vocabulary.md` canonical conventions, `logic/08` §roads
//!   and §landuse, `logic/12` §scene-cover);
//! - [`pmath`]: transcendental functions that round the same everywhere,
//!   and [`plane`], the plane geometry built on them.
//!
//! The crate is serde-only and light: no I/O, no allocation-heavy work, and
//! its only other dependency is `blake3`.

#![deny(unsafe_code)]

pub mod biome;
pub mod cover;
pub mod function;
pub mod hash;
pub mod ids;
mod keys;
pub mod land_use;
pub mod plane;
pub mod pmath;
pub mod road;
pub mod settlement;
pub mod u64_str;

pub use biome::Biome;
pub use cover::Cover;
pub use function::{BuildingFunction, Craft};
pub use hash::{digest, hash, mix, subseed, tag, SplitMix64};
pub use ids::{BuildingId, NpcId, RealmId, SettlementId};
pub use land_use::LandUse;
pub use road::{CrossingKind, RoadClass};
pub use settlement::{SettlementFunction, Tier};
