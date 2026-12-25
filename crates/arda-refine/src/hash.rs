//! Deterministic integer hashing: every random choice in the crate is a pure
//! function of the world seed and global coordinates (goal 42, §8
//! determinism), so block generation order can never change the output.
//! The functions are `arda-ids`' and the stream `arda-wfc`'s, shared with the
//! town WFC (logic/09 §hash).

pub use arda_wfc::hash::{hash2, hash3, mix, signed, unit, Stream};
