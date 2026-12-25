//! Hand-rolled deterministic hashing and per-entity streams (goal-prompt §8).

use tektomancer_ids::{mix, SplitMix64};

/// Hash of a seed, a stage tag and two entity keys.
#[must_use]
pub fn hash(seed: u64, tag: &str, a: u64, b: u64) -> u64 {
    let mut h = mix(seed ^ 0xA5A5_5A5A_C3C3_3C3C);
    for byte in tag.bytes() {
        h = mix(h ^ u64::from(byte));
    }
    mix(mix(h ^ a) ^ b.rotate_left(17))
}

/// A per-entity random stream, subseeded from `(seed, tag, key)`.
#[derive(Debug, Clone)]
pub struct Stream(SplitMix64);

impl Stream {
    /// Opens the stream for one entity.
    #[must_use]
    pub fn new(seed: u64, tag: &str, key: u64) -> Self {
        Self(SplitMix64::after_first(hash(seed, tag, key, 0)))
    }

    /// Next raw value.
    pub const fn next_u64(&mut self) -> u64 {
        self.0.next_u64()
    }

    /// Uniform in `0..n` (0 when `n` is 0).
    pub fn below(&mut self, n: u64) -> u64 {
        self.0.below(n)
    }

    /// Uniform index into a slice of length `n`.
    pub fn pick(&mut self, n: usize) -> usize {
        usize::try_from(self.below(u64::try_from(n).unwrap_or(u64::MAX))).unwrap_or(0)
    }

    /// Signed jitter in `-span..=span`.
    pub fn jitter(&mut self, span: i64) -> i64 {
        if span <= 0 {
            return 0;
        }
        let n = u64::try_from(2 * span + 1).unwrap_or(1);
        i64::try_from(self.below(n)).unwrap_or(0) - span
    }
}
