//! Disjoint sets over indices (union–find with path halving).

/// A partition of `0..n`, each set represented by its smallest index.
#[derive(Debug, Clone)]
pub struct Sets(Vec<usize>);

impl Sets {
    /// `n` sets of one index each.
    #[must_use]
    pub fn new(n: usize) -> Self {
        Self((0..n).collect())
    }

    /// The smallest index of the set holding `i`.
    pub fn root(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }

    /// Joins the sets of `a` and `b`; false when they already were one.
    pub fn join(&mut self, a: usize, b: usize) -> bool {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a.max(b)] = a.min(b);
        a != b
    }
}
