//! Deterministic integer hashing: every random choice in the crate is a pure
//! function of the world seed and global coordinates (goal 42, §8
//! determinism), so block generation order can never change the output.
//! The functions are `tektomancer-ids`' and the stream `tektomancer-wfc`'s, shared with the
//! town WFC (logic/09 §hash).

pub use tektomancer_wfc::hash::{hash2, hash3, mix, signed, unit, Stream};
