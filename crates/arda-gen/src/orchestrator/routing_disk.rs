//! Bounded private scratch for global routing. No final area file is read.

use super::routing::{CellIndex, CellRecord, Extent, RoutingStore, Tape, PAGE_CELLS};
use crate::hydrology::scratch::{
    evict, DiskMeter, FileError, IoWork, Page, Scratch, CACHE_CHARGE, PAGE as PAGE_BYTES,
};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
};

pub use crate::hydrology::scratch::DiskLimits;

const HEADER_BYTES: u64 = 32;
const MAGIC: &[u8; 8] = b"ARDARTP1";

/// An invalid scratch request, corrupted private record or actual filesystem failure.
#[derive(Debug, thiserror::Error)]
pub enum DiskError {
    /// Input, record or immutable terrain contract was violated.
    #[error("invalid routing scratch: {0}")]
    Invalid(&'static str),
    /// A caller reservation was exhausted before allocating/writing the next resource.
    #[error("routing scratch exceeded {0}")]
    Limit(&'static str),
    /// A scratch file operation failed.
    #[error("routing scratch I/O on {path}: {source}")]
    Io {
        /// Exact private file involved.
        path: PathBuf,
        /// Original operating-system error.
        #[source]
        source: std::io::Error,
    },
}

/// Distinguishes a fallible prepared-source error from routing scratch failure.
#[derive(Debug, thiserror::Error)]
pub enum CreateError<E> {
    /// Original prepared-file or source-stream failure, without substituting EOF.
    #[error("routing prepared source failed")]
    Input(#[source] E),
    /// Routing scratch admission or physical I/O failure.
    #[error(transparent)]
    Storage(#[from] DiskError),
}

impl From<FileError> for DiskError {
    fn from(error: FileError) -> Self {
        match error {
            FileError::Limit(resource) => Self::Limit(resource),
            FileError::Io { path, source } => Self::Io { path, source },
        }
    }
}
impl<E> From<FileError> for CreateError<E> {
    fn from(error: FileError) -> Self {
        Self::Storage(error.into())
    }
}

struct OrdinalTape {
    file: Scratch,
    length: u32,
}

/// Coherent FIFO page cache plus two bounded reusable on-disk ordinal tapes.
///
/// The directory is private to one generation transaction. File names are fixed;
/// an existing file is refused. Call `flush` before consuming the page artifact.
/// Drop only closes files and never hides an unsuccessful dirty-page write.
pub struct DiskRoutingStore {
    extent: Extent,
    records: Scratch,
    tapes: [OrdinalTape; 2],
    cache: BTreeMap<u32, Page>,
    fifo: VecDeque<u32>,
    capacity: usize,
    meter: DiskMeter,
}

impl DiskRoutingStore {
    /// Required physical file-length reservation for the domain, including page padding.
    #[must_use]
    pub fn scratch_required(extent: Extent) -> u64 {
        let n = u64::from(extent.cells());
        HEADER_BYTES + n.div_ceil(PAGE_CELLS as u64) * PAGE_BYTES as u64 + 8 * n
    }

    /// Streams fresh immutable records into private scratch within explicit limits.
    ///
    /// `prepared` supplies exactly N fresh records in row-major order. The cache
    /// starts empty, so the constructor never retains a full terrain grid. A
    /// failed source is reported apart from short input or a failed scratch
    /// operation, leaves private partial scratch and prevents publication.
    ///
    /// # Errors
    /// Rejects insufficient reservations, wrong record counts, non-fresh records,
    /// existing scratch files, or any failed filesystem operation.
    pub fn try_create<E>(
        directory: &Path,
        extent: Extent,
        prepared: impl IntoIterator<Item = Result<CellRecord, E>>,
        limits: DiskLimits,
    ) -> Result<Self, CreateError<E>> {
        let available = limits.cache_bytes / CACHE_CHARGE;
        if available < 2 {
            return Err(DiskError::Limit("cache bytes").into());
        }
        let capacity =
            usize::try_from(available - 1).map_err(|_| DiskError::Limit("cache entries"))?;
        if Self::scratch_required(extent) > limits.scratch_bytes {
            return Err(DiskError::Limit("scratch bytes").into());
        }
        let pages = u64::from(extent.cells()).div_ceil(PAGE_CELLS as u64);
        let initial_bytes = HEADER_BYTES + pages * PAGE_BYTES as u64;
        if u128::from(initial_bytes) > limits.io_bytes {
            return Err(DiskError::Limit("I/O bytes").into());
        }
        if 2 * (1 + pages) > limits.io_operations {
            return Err(DiskError::Limit("I/O operations").into());
        }
        let mut meter = DiskMeter {
            limits,
            work: IoWork::default(),
        };
        let mut records = Scratch::fresh(directory.join("routing.pages"))?;
        let tapes = [
            OrdinalTape {
                file: Scratch::fresh(directory.join("component.tape"))?,
                length: 0,
            },
            OrdinalTape {
                file: Scratch::fresh(directory.join("frontier.tape"))?,
                length: 0,
            },
        ];
        let mut header = [0_u8; 32];
        header[..8].copy_from_slice(MAGIC);
        header[8..12].copy_from_slice(&extent.width().to_le_bytes());
        header[12..16].copy_from_slice(&extent.height().to_le_bytes());
        header[16..20].copy_from_slice(&extent.cells().to_le_bytes());
        header[20..24].copy_from_slice(&(16_u32).to_le_bytes());
        records.write(0, &header, &mut meter)?;
        let mut source = prepared.into_iter();
        for page in 0..pages {
            let mut bytes = [0; PAGE_BYTES];
            for position in 0..PAGE_CELLS {
                let ordinal = page * PAGE_CELLS as u64 + position as u64;
                let record = if ordinal < u64::from(extent.cells()) {
                    let record = source
                        .next()
                        .transpose()
                        .map_err(CreateError::Input)?
                        .ok_or(DiskError::Invalid("too few prepared records"))?;
                    if record.encode()
                        != CellRecord::prepared(record.height(), record.is_marine()).encode()
                    {
                        return Err(DiskError::Invalid("prepared record is not fresh").into());
                    }
                    record
                } else {
                    CellRecord::prepared(0, false)
                };
                bytes[position * 16..position * 16 + 16].copy_from_slice(&record.encode());
            }
            records.write(HEADER_BYTES + page * PAGE_BYTES as u64, &bytes, &mut meter)?;
        }
        if source
            .next()
            .transpose()
            .map_err(CreateError::Input)?
            .is_some()
        {
            return Err(DiskError::Invalid("too many prepared records").into());
        }
        Ok(Self {
            extent,
            records,
            tapes,
            cache: BTreeMap::new(),
            fifo: VecDeque::new(),
            capacity,
            meter,
        })
    }

    fn evict(&mut self) -> Result<(), DiskError> {
        let (records, meter) = (&mut self.records, &mut self.meter);
        evict(&mut self.cache, &mut self.fifo, |id, bytes| {
            records.write(page_offset(id), bytes, meter)
        })?;
        Ok(())
    }
    /// Reads one page and validates each of its records.
    fn load(&mut self, id: u32) -> Result<Box<[u8; PAGE_BYTES]>, DiskError> {
        let mut bytes = Box::new([0; PAGE_BYTES]);
        self.records
            .read(page_offset(id), &mut bytes[..], &mut self.meter)?;
        let first = u64::from(id) * PAGE_CELLS as u64;
        for (ordinal, row) in (first..).zip(bytes.as_chunks::<16>().0) {
            if ordinal < u64::from(self.extent.cells()) {
                let at = u32::try_from(ordinal)
                    .ok()
                    .and_then(|raw| CellIndex::new(raw, self.extent))
                    .ok_or(DiskError::Invalid("ordinal"))?;
                CellRecord::decode(*row, self.extent, at)
                    .ok_or(DiskError::Invalid("stored record"))?;
            } else if *row != CellRecord::prepared(0, false).encode() {
                return Err(DiskError::Invalid("page padding"));
            }
        }
        Ok(bytes)
    }
    /// The resident page holding one record, and the record's offset.
    fn slot(&mut self, at: CellIndex) -> Result<(&mut Page, usize), DiskError> {
        if !self.extent.holds(at) {
            return Err(DiskError::Invalid("cell index"));
        }
        let id = at.raw() / 256;
        let offset =
            usize::try_from(at.raw() % 256).map_err(|_| DiskError::Invalid("cell offset"))? * 16;
        if !self.cache.contains_key(&id) {
            if self.cache.len() == self.capacity {
                self.evict()?;
            }
            let bytes = self.load(id)?;
            self.cache.insert(
                id,
                Page {
                    bytes,
                    dirty: false,
                },
            );
            self.fifo.push_back(id);
        }
        let page = self.cache.get_mut(&id);
        Ok((page.ok_or(DiskError::Invalid("cache entry"))?, offset))
    }
    /// Replaces one stored record by what `change` makes of it.
    fn update(
        &mut self,
        at: CellIndex,
        change: impl FnOnce(CellRecord) -> Result<CellRecord, DiskError>,
    ) -> Result<(), DiskError> {
        let extent = self.extent;
        let (page, offset) = self.slot(at)?;
        let record = change(stored(page, offset, extent, at)?)?;
        page.bytes[offset..offset + 16].copy_from_slice(&record.encode());
        page.dirty = true;
        Ok(())
    }

    /// Writes every dirty page before the next stage consumes its records.
    ///
    /// # Errors
    /// Propagates exhausted I/O budgets and write failures; failure aborts publication.
    pub fn flush(&mut self) -> Result<(), DiskError> {
        while !self.fifo.is_empty() {
            self.evict()?;
        }
        Ok(())
    }
}
fn page_offset(id: u32) -> u64 {
    HEADER_BYTES + u64::from(id) * PAGE_BYTES as u64
}
fn stored(
    page: &Page,
    offset: usize,
    extent: Extent,
    at: CellIndex,
) -> Result<CellRecord, DiskError> {
    let row = page.bytes[offset..offset + 16]
        .try_into()
        .map_err(|_| DiskError::Invalid("record width"))?;
    CellRecord::decode(row, extent, at).ok_or(DiskError::Invalid("stored record"))
}

impl RoutingStore for DiskRoutingStore {
    type Error = DiskError;
    fn extent(&self) -> Extent {
        self.extent
    }
    fn read(&mut self, at: CellIndex) -> Result<CellRecord, Self::Error> {
        let extent = self.extent;
        let (page, offset) = self.slot(at)?;
        stored(page, offset, extent, at)
    }
    fn write(&mut self, at: CellIndex, record: CellRecord) -> Result<(), Self::Error> {
        let extent = self.extent;
        self.update(at, |old| {
            if (old.height(), old.is_marine()) != (record.height(), record.is_marine()) {
                return Err(DiskError::Invalid("immutable terrain"));
            }
            CellRecord::decode(record.encode(), extent, at)
                .ok_or(DiskError::Invalid("replacement record"))
        })
    }
    fn mark_marine(&mut self, at: CellIndex) -> Result<(), Self::Error> {
        self.update(at, |old| {
            if old.height() > 0 || old != CellRecord::prepared(old.height(), false) {
                return Err(DiskError::Invalid("fresh marine flood cell"));
            }
            Ok(CellRecord::prepared(old.height(), true))
        })
    }
    fn clear(&mut self, tape: Tape) -> Result<(), Self::Error> {
        self.tapes[tape.slot()].length = 0;
        Ok(())
    }
    fn len(&self, tape: Tape) -> u32 {
        self.tapes[tape.slot()].length
    }
    fn push(&mut self, tape: Tape, at: CellIndex) -> Result<(), Self::Error> {
        if !self.extent.holds(at) {
            return Err(DiskError::Invalid("cell index"));
        }
        let tape = &mut self.tapes[tape.slot()];
        if tape.length >= self.extent.cells() {
            return Err(DiskError::Limit("ordinal tape entries"));
        }
        tape.file.write(
            u64::from(tape.length) * 4,
            &at.raw().to_le_bytes(),
            &mut self.meter,
        )?;
        tape.length += 1;
        Ok(())
    }
    fn get(&mut self, tape: Tape, position: u32) -> Result<CellIndex, Self::Error> {
        let tape = &mut self.tapes[tape.slot()];
        if position >= tape.length {
            return Err(DiskError::Invalid("unwritten tape position"));
        }
        let mut bytes = [0; 4];
        tape.file
            .read(u64::from(position) * 4, &mut bytes, &mut self.meter)?;
        CellIndex::new(u32::from_le_bytes(bytes), self.extent)
            .ok_or(DiskError::Invalid("stored tape ordinal"))
    }
}

#[cfg(test)]
mod tests;
