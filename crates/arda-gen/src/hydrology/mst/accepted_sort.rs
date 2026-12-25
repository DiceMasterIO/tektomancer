//! Bounded external ordering of accepted physical MST witnesses.
use super::routing::Extent;
use super::saddles::Saddle;
use crate::hydrology::external_sort::{
    add, batch_passes, mul, path_bytes, size, ExternalSort, Reader, Refusal, SortBudget, Writer,
    FAN_IN,
};
use std::path::{Path, PathBuf};
mod limits;
mod reader;
mod runs;
pub use crate::hydrology::external_sort::SortWork;
pub use limits::{ReadLimits, SortLimits};
pub use reader::EdgeReader;

/// Bytes of one stored row.
const ROW: u64 = 32;
type Result<T> = std::result::Result<T, SortError>;
/// Private-stage rejection. Partial files are owned by the parent transaction.
#[derive(Debug, thiserror::Error)]
pub enum SortError {
    /// An actual filesystem operation failed.
    #[error("accepted-edge storage failed: {0}")]
    Io(#[from] std::io::Error),
    /// A count, byte offset or resource reservation overflowed.
    #[error("accepted-edge arithmetic overflow")]
    Overflow,
    /// The supplied edge, capacity or phase is invalid.
    #[error("invalid accepted-edge input: {0}")]
    Invalid(&'static str),
    /// A declared resource ceiling was insufficient or exhausted.
    #[error("accepted-edge resource limit: {0}")]
    Limit(&'static str),
    /// Two records have the same canonical hierarchy key.
    #[error("duplicate accepted edge")]
    Duplicate,
    /// Private bytes violate the checked codec or ordering.
    #[error("corrupt accepted-edge stream: {0}")]
    Corrupt(&'static str),
    /// A prior operation aborted this owner.
    #[error("accepted-edge owner is poisoned")]
    Poisoned,
}
impl From<Refusal> for SortError {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Overflow => Self::Overflow,
            Refusal::Invalid(what) => Self::Invalid(what),
            Refusal::Limit(what) => Self::Limit(what),
            Refusal::Duplicate => Self::Duplicate,
            Refusal::Corrupt(what) => Self::Corrupt(what),
        }
    }
}
/// The admitted ceilings and the work charged against them.
pub(crate) struct Budget {
    limits: SortLimits,
    work: SortWork,
}
impl SortBudget for Budget {
    type Error = SortError;
    fn account(&mut self) -> (SortWork, &mut SortWork) {
        let admitted = SortWork {
            io_bytes: self.limits.io_bytes,
            io_operations: self.limits.io_operations,
            comparisons: self.limits.comparisons,
        };
        (admitted, &mut self.work)
    }
}
/// Accepted edges only, with bounded runs and no candidate-edge archive.
/// The parent owns file cleanup; every failed push permanently poisons this owner.
pub struct AcceptedSorter {
    sort: ExternalSort<Extent>,
    extent: Extent,
    expected: u64,
    budget: Budget,
    poisoned: bool,
}
impl AcceptedSorter {
    /// Claims a fresh private namespace after complete resource admission.
    ///
    /// # Errors
    /// Fails before file creation on invalid bounds; refuses existing files and I/O failure.
    pub fn create(
        directory: &Path,
        extent: Extent,
        expected_edges: u64,
        limits: SortLimits,
    ) -> Result<Self> {
        let need = SortLimits::required(directory, expected_edges, limits.buffer_records)?;
        for (ok, name) in [
            (limits.ram_bytes >= need.ram_bytes, "RAM"),
            (limits.scratch_bytes >= need.scratch_bytes, "scratch"),
            (limits.io_bytes >= need.io_bytes, "I/O bytes"),
            (limits.io_operations >= need.io_operations, "I/O operations"),
            (limits.comparisons >= need.comparisons, "comparisons"),
        ] {
            if !ok {
                return Err(SortError::Limit(name));
            }
        }
        let mut budget = Budget {
            limits,
            work: SortWork::default(),
        };
        let rows = need.buffer_records;
        let sort = ExternalSort::claim(directory, "accepted-sort.lock", extent, rows, &mut budget)?;
        Ok(Self {
            sort,
            extent,
            expected: expected_edges,
            budget,
            poisoned: false,
        })
    }
    /// Appends one accepted edge; duplicate keys are errors, never deduplicated.
    ///
    /// # Errors
    /// Any invalid edge, excess count, comparison/I/O limit or actual I/O failure poisons this owner.
    pub fn push(&mut self, edge: Saddle) -> Result<()> {
        self.push_inner(edge).inspect_err(|_| self.poisoned = true)
    }
    fn push_inner(&mut self, edge: Saddle) -> Result<()> {
        if self.poisoned {
            return Err(SortError::Poisoned);
        }
        if self.sort.count() >= self.expected {
            return Err(SortError::Limit("edges"));
        }
        if !edge.is_canonical(self.extent) {
            return Err(SortError::Invalid("saddle"));
        }
        self.sort.push(edge, &mut self.budget)
    }
    /// Completes ordering and transfers the remaining budget to one bounded reader.
    /// The final sorted private run remains owned by the parent transaction.
    ///
    /// # Errors
    /// Refuses poisoned/count-mismatched state, duplicate/corrupt edges and exhausted or failed work.
    pub fn finish(mut self) -> Result<EdgeReader> {
        if self.poisoned {
            return Err(SortError::Poisoned);
        }
        let count = self.sort.count();
        if count != self.expected {
            return Err(SortError::Invalid("expected edge count"));
        }
        let path = self.sort.finish(&mut self.budget)?;
        if count == 0 {
            // An empty stream is still one checked file to replay.
            Writer::create(&path, self.extent, 0, &mut self.budget)?.finish(0, &mut self.budget)?;
        }
        let reader = Reader::open(&path, self.extent, count, &mut self.budget)?;
        Ok(EdgeReader {
            reader,
            path,
            extent: self.extent,
            count,
            remaining: count,
            budget: self.budget,
            failed: false,
        })
    }
}
