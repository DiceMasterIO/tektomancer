//! Keyed, order-independent randomness (goal-prompt §8: hand-rolled PRNG).
//!
//! Every decision is keyed by `(seed, domain, a, b)` through blake3, so a
//! value never depends on how many other values were drawn before it.

use tektomancer_ids::hash::{digest_words, SplitMix64};

/// A 64-bit keyed hash of `(seed, domain, a, b)`.
#[must_use]
pub fn hash(seed: u64, domain: &str, a: u64, b: u64) -> u64 {
    digest_words(&[
        &seed.to_le_bytes(),
        domain.as_bytes(),
        &[0xA5],
        &a.to_le_bytes(),
        &b.to_le_bytes(),
    ])[0]
}

/// A stream seeded from a keyed hash, for short local sequences.
#[derive(Debug, Clone)]
pub struct Stream(SplitMix64);

impl Stream {
    /// A stream for one entity and purpose.
    #[must_use]
    pub fn new(seed: u64, domain: &str, a: u64, b: u64) -> Self {
        Self(SplitMix64::new(hash(seed, domain, a, b)))
    }

    /// Next raw value.
    pub const fn next_u64(&mut self) -> u64 {
        self.0.next_u64()
    }

    /// Uniform in `0..n` (0 when `n` is 0).
    pub const fn below(&mut self, n: u64) -> u64 {
        self.0.below_rem(n)
    }

    /// Uniform in `lo..=hi` (returns `lo` when the range is empty).
    pub fn range(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo {
            return lo;
        }
        let span = hi.abs_diff(lo).saturating_add(1);
        lo.saturating_add(crate::num::i64_of(self.below(span)))
    }

    /// True with probability `per_mille / 1000`.
    pub fn chance(&mut self, per_mille: u64) -> bool {
        self.below(1000) < per_mille
    }

    /// A uniformly chosen element.
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        let n = crate::num::u64_of_usize(items.len());
        items.get(crate::num::usize_of(self.below(n)))
    }
}
