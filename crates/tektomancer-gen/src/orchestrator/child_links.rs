//! Bounded external child-link ordering for a private hierarchy transaction.
use crate::hydrology::external_sort::{
    add, batch_passes, mul, path_bytes, size, ExternalSort, Reader, Refusal, SortBudget, FAN_IN,
};
use std::{
    cmp::Ordering,
    fs::{self, File},
    path::{Path, PathBuf},
};
use tektomancer_core::{formats::hydrology::TableSpan, hydrology::BasinId};

mod limits;
mod runs;
mod spans;
pub use crate::hydrology::external_sort::SortWork as ChildWork;
pub use limits::ChildLimits;
use runs::{Pair, Pairs, Writer};
use spans::write_span;

const PAGE_ROWS: u64 = 170;
const SPAN_BYTES: usize = 24;
const PAGE_BYTES: usize = 170 * SPAN_BYTES;
/// Final fixed-width child identifiers, retained after successful completion.
pub const CHILD_FILE: &str = "children.u64le";
/// Final `(parent, child offset, child count)` index, all little-endian u64.
pub const SPAN_FILE: &str = "child-spans.bin";

#[derive(Debug, thiserror::Error)]
/// Private-stage failure; a failed instance cannot subsequently publish success.
pub enum ChildError {
    /// An actual filesystem operation failed.
    #[error("child-link storage failed: {0}")]
    Io(#[from] std::io::Error),
    /// Checked count, offset or reservation arithmetic overflowed.
    #[error("child-link arithmetic overflow")]
    Overflow,
    /// The supplied capacity or phase is invalid.
    #[error("invalid child-link input: {0}")]
    Invalid(&'static str),
    /// A declared resource reservation is insufficient or exhausted.
    #[error("child-link resource limit: {0}")]
    Limit(&'static str),
    /// One parent/child pair appears more than once.
    #[error("duplicate child-link pair")]
    Duplicate,
    /// Private bytes do not match their known extent or sorted codec.
    #[error("corrupt child-link file: {0}")]
    Corrupt(&'static str),
    /// An earlier error has permanently aborted this private instance.
    #[error("child-link instance is poisoned")]
    Poisoned,
}
type Result<T> = std::result::Result<T, ChildError>;
impl From<Refusal> for ChildError {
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
    limit: ChildLimits,
    work: ChildWork,
}
impl SortBudget for Budget {
    type Error = ChildError;
    fn account(&mut self) -> (ChildWork, &mut ChildWork) {
        let admitted = ChildWork {
            io_bytes: self.limit.io_bytes,
            io_operations: self.limit.io_operations,
            comparisons: self.limit.comparisons,
        };
        (admitted, &mut self.work)
    }
}
enum Stage {
    Writing(ExternalSort<Pairs>),
    /// The completed span file with its row count and the child count it covers.
    Ready {
        file: File,
        spans: u64,
        links: u64,
    },
    Poisoned,
}
fn writing(stage: &mut Stage) -> Result<&mut ExternalSort<Pairs>> {
    match stage {
        Stage::Writing(sort) => Ok(sort),
        Stage::Ready { .. } => Err(ChildError::Invalid("already finished")),
        Stage::Poisoned => Err(ChildError::Poisoned),
    }
}
/// One private external sort plus a bounded page cache for parent-span lookups.
/// The parent transaction owns cleanup, including all files left after any error.
pub struct DiskChildLinks {
    directory: PathBuf,
    budget: Budget,
    stage: Stage,
    cache: [u8; PAGE_BYTES],
    cache_page: Option<u64>,
    cache_rows: usize,
}
impl DiskChildLinks {
    /// Claims fresh private filenames in an existing transaction directory.
    ///
    /// # Errors
    /// Rejects insufficient construction reservations before any filesystem mutation.
    pub fn create(directory: &Path, limits: ChildLimits) -> Result<Self> {
        let need = ChildLimits::required(directory, limits.buffer_records, limits.max_links)?;
        if limits.ram_bytes < need.ram_bytes {
            return Err(ChildError::Limit("RAM"));
        }
        if limits.scratch_bytes < need.scratch_bytes {
            return Err(ChildError::Limit("scratch"));
        }
        if limits.io_bytes < need.io_bytes || limits.io_operations < need.io_operations {
            return Err(ChildError::Limit("construction I/O"));
        }
        if limits.comparisons < need.comparisons {
            return Err(ChildError::Limit("construction comparisons"));
        }
        let mut budget = Budget {
            limit: limits,
            work: ChildWork::default(),
        };
        let rows = need.buffer_records;
        let sort = ExternalSort::claim(directory, "child-links.lock", Pairs, rows, &mut budget)?;
        Ok(Self {
            directory: directory.to_path_buf(),
            budget,
            stage: Stage::Writing(sort),
            cache: [0; PAGE_BYTES],
            cache_page: None,
            cache_rows: 0,
        })
    }
    fn abort<T>(&mut self, result: Result<T>) -> Result<T> {
        if result.is_err() {
            self.stage = Stage::Poisoned;
        }
        result
    }
    /// Appends one immutable parent/child relation; a full batch becomes a sorted run.
    ///
    /// # Errors
    /// Invalid stage, self-links, duplicates and all admitted-resource/I/O failures abort the instance.
    pub fn push(&mut self, parent: BasinId, child: BasinId) -> Result<()> {
        let result = self.push_inner(parent, child);
        self.abort(result)
    }
    fn push_inner(&mut self, parent: BasinId, child: BasinId) -> Result<()> {
        let sort = writing(&mut self.stage)?;
        if parent == child {
            return Err(ChildError::Invalid("self child"));
        }
        if sort.count() >= self.budget.limit.max_links {
            return Err(ChildError::Limit("links"));
        }
        let pair = Pair {
            parent: parent.0,
            child: child.0,
        };
        sort.push(pair, &mut self.budget)
    }
    /// Completes the sorted child table and parent-span index, preserving final files.
    ///
    /// # Errors
    /// Count disagreement, duplicate links, corrupt runs or any failed operation poison the instance.
    pub fn finish(&mut self, expected_count: u64) -> Result<()> {
        let result = self.finish_inner(expected_count);
        self.abort(result)
    }
    fn finish_inner(&mut self, expected_count: u64) -> Result<()> {
        let sort = writing(&mut self.stage)?;
        let links = sort.count();
        if expected_count != links {
            return Err(ChildError::Invalid("expected link count"));
        }
        let run = sort.finish(&mut self.budget)?;
        let mut children = Writer::create(&self.directory.join(CHILD_FILE), &mut self.budget)?;
        let mut spans = Writer::create(&self.directory.join(SPAN_FILE), &mut self.budget)?;
        let mut parent = None;
        let mut offset = 0;
        let mut group_count = 0;
        let mut span_count = 0;
        if links != 0 {
            let mut reader = Reader::open(&run, Pairs, links, &mut self.budget)?;
            reader.advance(&mut self.budget)?;
            while let Some(pair) = reader.head {
                if let Some(old) = parent {
                    if self.budget.compare(&old, &pair.parent)? != Ordering::Equal {
                        write_span(&mut spans, old, offset, group_count, &mut self.budget)?;
                        span_count = add(span_count, 1)?;
                        offset = add(offset, group_count)?;
                        group_count = 0;
                    }
                }
                parent = Some(pair.parent);
                group_count = add(group_count, 1)?;
                children.row(&pair.child.to_le_bytes(), &mut self.budget)?;
                reader.advance(&mut self.budget)?;
            }
        }
        if let Some(parent) = parent {
            write_span(&mut spans, parent, offset, group_count, &mut self.budget)?;
            span_count = add(span_count, 1)?;
        }
        children.finish(mul(links, 8)?, &mut self.budget)?;
        spans.finish(mul(span_count, 24)?, &mut self.budget)?;
        if links != 0 {
            self.budget.io(0)?;
            fs::remove_file(run)?;
        }
        self.budget.io(0)?;
        let file = File::open(self.directory.join(SPAN_FILE))?;
        self.budget.io(0)?;
        if file.metadata()?.len() != mul(span_count, 24)? {
            return Err(ChildError::Corrupt("span extent"));
        }
        self.stage = Stage::Ready {
            file,
            spans: span_count,
            links,
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests;
