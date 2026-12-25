//! The child-link run codec, bare sorted (parent, child) pairs, and the plain
//! byte writer of the two final tables.
use super::{Budget, ChildError};
use crate::hydrology::external_sort::{self, RunFormat};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Pair {
    pub(super) parent: u64,
    pub(super) child: u64,
}
#[derive(Clone, Copy)]
pub(super) struct Pairs;
impl RunFormat for Pairs {
    type Budget = Budget;
    type Row = Pair;
    type Key = Pair;
    type Bytes = [u8; 16];
    type Header = [u8; 0];
    const WIDTH: usize = 16;
    const STEM: &'static str = "child-run";
    const WRONG_LENGTH: &'static str = "run length";
    const WRONG_ORDER: &'static str = "unordered run";
    fn header(self, _: u64) -> [u8; 0] {
        []
    }
    fn encode(self, pair: Pair) -> [u8; 16] {
        let mut b = [0; 16];
        b[..8].copy_from_slice(&pair.parent.to_le_bytes());
        b[8..].copy_from_slice(&pair.child.to_le_bytes());
        b
    }
    fn decode(self, bytes: &[u8]) -> Result<Pair, &'static str> {
        let ([parent, child], []) = bytes.as_chunks::<8>() else {
            return Err("pair width");
        };
        let pair = Pair {
            parent: u64::from_le_bytes(*parent),
            child: u64::from_le_bytes(*child),
        };
        if pair.parent == pair.child {
            return Err("self child");
        }
        Ok(pair)
    }
    fn key(self, pair: Pair) -> Pair {
        pair
    }
}

/// A final table: plain rows, without a header or an order of their own.
pub(super) struct Table;
pub(super) type Writer = external_sort::Writer<Table>;
impl Writer {
    pub(super) fn create(path: &Path, budget: &mut Budget) -> Result<Self, ChildError> {
        Self::open(path, Table, budget)
    }
    pub(super) fn row(&mut self, row: &[u8], budget: &mut Budget) -> Result<(), ChildError> {
        self.put(row, budget)
    }
    pub(super) fn finish(self, length: u64, budget: &mut Budget) -> Result<(), ChildError> {
        self.close(length, budget)
    }
}
