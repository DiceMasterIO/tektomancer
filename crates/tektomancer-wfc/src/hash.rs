//! Deterministic integer hashing for every tactical WFC (logic/09 §hash): the
//! shared functions of `tektomancer-ids`, and the draws inside one problem.

use tektomancer_ids::SplitMix64;

pub use tektomancer_ids::hash::{hash2, hash3, mix, signed, unit};

/// A tiny deterministic generator for sequential draws inside one problem.
#[derive(Debug, Clone)]
pub struct Stream(SplitMix64);

impl Stream {
    /// A stream keyed by seed, tag and position.
    #[must_use]
    pub const fn new(seed: u64, tag: u64, x: i64, y: i64) -> Self {
        Self(SplitMix64::after_first(hash2(seed, tag, x, y)))
    }

    /// Next 64-bit word.
    pub const fn next_u64(&mut self) -> u64 {
        self.0.next_u64()
    }

    /// Next value in `[0, 1)`.
    pub fn next_unit(&mut self) -> f64 {
        unit(self.next_u64())
    }

    /// Next value in `0..n` (`0` when `n` is 0).
    pub const fn below(&mut self, n: u64) -> u64 {
        self.0.below_rem(n)
    }
}
