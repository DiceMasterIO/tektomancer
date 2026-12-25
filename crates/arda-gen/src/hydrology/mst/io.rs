//! Checked private MST I/O and fixed minimum/header records.
use super::hierarchy::Minimum;
use super::routing::{CellIndex, Extent};
use crate::hydrology::scratch::{checksum, FileError, IoMeter};
use std::path::PathBuf;
// The accepted sorter is admitted and counted separately.
pub use crate::hydrology::scratch::IoWork;
pub(crate) use crate::hydrology::scratch::Scratch;
/// All non-routing producer/storage failures.
#[derive(Debug, thiserror::Error)]
pub enum StageError {
    /// A malformed indexed record, topology binding or lifecycle.
    #[error("invalid MST input: {0}")]
    Invalid(&'static str),
    /// No outgoing witness connects the remaining components.
    #[error("physical MST graph is disconnected")]
    Disconnected,
    /// An accepted nonduplicate edge or a corrupt union link creates a cycle.
    #[error("physical MST contains an unexpected cycle")]
    Cycle,
    /// A declared resource reservation is exhausted.
    #[error("MST exceeded {0}")]
    Limit(&'static str),
    /// The routing authority has more closed terminals than were admitted.
    #[error("MST closed leaves {observed} exceed limit {limit}")]
    ClosedLeafLimit {
        /// Actual closed terminals in the final routing authority.
        observed: u32,
        /// Admitted maximum closed terminals.
        limit: u64,
    },
    /// Underlying failure on a private file.
    #[error("MST I/O on {path}: {source}")]
    Io {
        /// Exact private path.
        path: PathBuf,
        /// Operating-system failure.
        #[source]
        source: std::io::Error,
    },
}
pub(crate) type Result<T> = std::result::Result<T, StageError>;
impl From<FileError> for StageError {
    fn from(error: FileError) -> Self {
        match error {
            FileError::Limit(resource) => Self::Limit(resource),
            FileError::Io { path, source } => Self::Io { path, source },
        }
    }
}
/// The I/O left to the producer, handed on to its final minimum stream.
pub(crate) struct Meter {
    pub bytes: u128,
    pub operations: u64,
    pub work: IoWork,
}
impl Meter {
    pub fn new(bytes: u128, operations: u64) -> Self {
        Self {
            bytes,
            operations,
            work: IoWork::default(),
        }
    }
}
impl IoMeter for Meter {
    fn account(&mut self) -> (u128, u64, &mut IoWork) {
        (self.bytes, self.operations, &mut self.work)
    }
}
pub(crate) fn minimum_bytes(m: Minimum) -> [u8; 16] {
    let mut b = [0; 16];
    b[..4].copy_from_slice(&m.at.raw().to_le_bytes());
    b[4..8].copy_from_slice(&m.floor_mm.to_le_bytes());
    let s = checksum(&b[..8]);
    b[8..].copy_from_slice(&s.to_le_bytes());
    b
}
pub(crate) fn minimum(b: &[u8], e: Extent) -> Result<Minimum> {
    if b.len() != 16 {
        return Err(StageError::Invalid("minimum width"));
    }
    let u = |i| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let h = u64::from_le_bytes(
        b[8..]
            .try_into()
            .map_err(|_| StageError::Invalid("minimum checksum"))?,
    );
    if h != checksum(&b[..8]) {
        return Err(StageError::Invalid("minimum checksum"));
    }
    Ok(Minimum {
        at: CellIndex::new(u(0), e).ok_or(StageError::Invalid("minimum extent"))?,
        floor_mm: i32::from_le_bytes(
            b[4..8]
                .try_into()
                .map_err(|_| StageError::Invalid("floor width"))?,
        ),
    })
}
pub(crate) fn header(e: Extent, kind: u8, count: u64, width: u32) -> Result<[u8; 64]> {
    let mut b = [0; 64];
    b[..8].copy_from_slice(b"ARDAMST1");
    b[8] = kind;
    b[16..24].copy_from_slice(&count.to_le_bytes());
    b[24..28].copy_from_slice(&width.to_le_bytes());
    b[28..32].copy_from_slice(&e.width().to_le_bytes());
    b[32..36].copy_from_slice(&e.height().to_le_bytes());
    let s = checksum(&b[..56]);
    b[56..].copy_from_slice(&s.to_le_bytes());
    Ok(b)
}
/// Whether a private table begins with `header` and is exactly `length` bytes long.
pub(crate) fn matches(
    file: &mut Scratch,
    header: &[u8; 64],
    length: u64,
    meter: &mut Meter,
) -> Result<bool> {
    let mut stored = [0; 64];
    file.read(0, &mut stored, meter)?;
    Ok(stored == *header && file.length(meter)? == length)
}
/// Checks the header and length of the complete minimum table.
pub(crate) fn check_minima(
    file: &mut Scratch,
    extent: Extent,
    count: u32,
    meter: &mut Meter,
) -> Result<()> {
    let rows = u64::from(count);
    if matches(file, &header(extent, 0, rows, 16)?, 64 + rows * 16, meter)? {
        Ok(())
    } else {
        Err(StageError::Invalid("minimum header/length"))
    }
}
