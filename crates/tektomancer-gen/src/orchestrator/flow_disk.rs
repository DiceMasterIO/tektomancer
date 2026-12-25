//! Bounded private fine-flow records; no fine-cell flow array is retained in RAM.
#![deny(missing_docs)]

use crate::hydrology::fine_flow::{FlowMetrics, FlowRecord, FlowStore};
use crate::hydrology::routing::{CellIndex, Extent};
use crate::hydrology::scratch::{
    checksum, evict, read_at, write_at, FileError, IoMeter, IoWork, Page, Scratch, PAGE,
};
use std::collections::{BTreeMap, VecDeque};
use std::fs::File;
use std::path::{Path, PathBuf};
use tektomancer_core::hydrology::BasinId;

mod codec;
use codec::header;
pub use codec::{decode_record, encode_record};

const HEADER: usize = 64;
const ROW: usize = 80;
const PER_PAGE: u64 = 51;

/// Admission applies to this handle; the transaction also charges every replay handle.
#[derive(Debug, Clone, Copy)]
pub struct FlowLimits {
    /// Maximum resident pages, including dirty pages awaiting successful eviction.
    pub cache_pages: u32,
    /// Cache, transient page, index, queue and path payload reservation.
    pub ram_bytes: u64,
    /// Complete private file length.
    pub scratch_bytes: u64,
    /// Attempted payload bytes, including failed actual I/O.
    pub io_bytes: u128,
    /// Attempted opens, metadata, seeks and payload operations.
    pub io_operations: u64,
}

/// A checked private-record, admission or filesystem failure.
#[derive(Debug, thiserror::Error)]
pub enum FlowDiskError {
    /// File or record authority is inconsistent.
    #[error("invalid fine-flow storage: {0}")]
    Invalid(&'static str),
    /// Admission, allocation or I/O ceiling failed.
    #[error("fine-flow storage exceeded {0}")]
    Limit(&'static str),
    /// Original filesystem failure at the exact owned path.
    #[error("fine-flow I/O on {path}: {source}")]
    Io {
        /// Actual private file involved.
        path: PathBuf,
        /// Original operating-system error.
        #[source]
        source: std::io::Error,
    },
}
type Result<T> = std::result::Result<T, FlowDiskError>;
impl From<FileError> for FlowDiskError {
    fn from(error: FileError) -> Self {
        match error {
            FileError::Limit(_) => Self::Limit("I/O"),
            FileError::Io { path, source } => Self::Io { path, source },
        }
    }
}

/// A source error remains distinct from failure to persist its generated record.
#[derive(Debug, thiserror::Error)]
pub enum CreateError<E> {
    /// Original prepared/forcing/annual source failure.
    #[error("fine-flow source failed")]
    Input(#[source] E),
    /// Exact private storage failure.
    #[error(transparent)]
    Storage(#[from] FlowDiskError),
}
impl<E> From<FileError> for CreateError<E> {
    fn from(error: FileError) -> Self {
        Self::Storage(error.into())
    }
}

fn invalid(reason: &'static str) -> FlowDiskError {
    FlowDiskError::Invalid(reason)
}
fn get<const N: usize>(b: &[u8], at: usize) -> Result<[u8; N]> {
    b.get(at..at + N)
        .ok_or_else(|| invalid("short record"))?
        .try_into()
        .map_err(|_| invalid("record slice"))
}

/// Complete file payload, including initialized final-page padding.
#[must_use]
pub fn scratch_required(extent: Extent) -> u64 {
    64 + u64::from(extent.cells()).div_ceil(PER_PAGE) * 4096
}
/// Conservative cache and temporary-buffer bound checked before cloning paths.
pub fn ram_required(path: &Path, cache_pages: u32) -> Result<u64> {
    if cache_pages == 0 {
        return Err(invalid("empty cache"));
    }
    let path_bytes = u64::try_from(path.as_os_str().as_encoded_bytes().len())
        .map_err(|_| FlowDiskError::Limit("path length"))?;
    u64::from(cache_pages)
        .checked_mul(8192)
        .and_then(|n| n.checked_add(16384))
        .and_then(|n| path_bytes.checked_mul(4).and_then(|p| n.checked_add(p)))
        .ok_or(FlowDiskError::Limit("RAM arithmetic"))
}
fn admit(path: &Path, extent: Extent, limits: FlowLimits) -> Result<()> {
    if ram_required(path, limits.cache_pages)? > limits.ram_bytes
        || scratch_required(extent) > limits.scratch_bytes
    {
        return Err(FlowDiskError::Limit("RAM or scratch"));
    }
    Ok(())
}

struct Meter {
    limits: FlowLimits,
    work: IoWork,
}
impl IoMeter for Meter {
    fn account(&mut self) -> (u128, u64, &mut IoWork) {
        let limits = self.limits;
        (limits.io_bytes, limits.io_operations, &mut self.work)
    }
}

/// A single private fixed-record file with bounded FIFO pages and explicit fallible flush.
/// Drop closes handles; it never hides a failed write by silently flushing dirty records.
pub struct DiskFlowStore {
    path: PathBuf,
    extent: Extent,
    file: File,
    cache: BTreeMap<u64, Page>,
    fifo: VecDeque<u64>,
    meter: Meter,
}
impl DiskFlowStore {
    /// Fresh exclusive creation from a canonical fallible source, one record per ordinal.
    /// An interrupted file remains private and cannot be used as completed solved input.
    pub fn create<E>(
        path: &Path,
        extent: Extent,
        input: impl IntoIterator<Item = std::result::Result<FlowRecord, E>>,
        limits: FlowLimits,
    ) -> std::result::Result<Self, CreateError<E>> {
        admit(path, extent, limits)?;
        let length = scratch_required(extent);
        let page_count = u64::from(extent.cells()).div_ceil(PER_PAGE);
        if limits.io_bytes < u128::from(length) || limits.io_operations < 2 + page_count {
            return Err(FlowDiskError::Limit("initialization I/O").into());
        }
        let mut meter = Meter {
            limits,
            work: IoWork::default(),
        };
        let mut file = Scratch::create(path.to_path_buf(), &mut meter)?;
        file.append(&header(extent), &mut meter)?;
        let mut input = input.into_iter();
        for page in 0..page_count {
            let mut bytes = [0; PAGE];
            for slot in 0..PER_PAGE {
                let raw = page * PER_PAGE + slot;
                if raw >= u64::from(extent.cells()) {
                    break;
                }
                let record = input
                    .next()
                    .ok_or_else(|| invalid("short source"))?
                    .map_err(CreateError::Input)?;
                if record.visited
                    || record.parent.is_some()
                    || record.selected != 0
                    || record.exterior
                    || record.metrics
                        != (FlowMetrics {
                            scalar_annual: record.metrics.scalar_annual,
                            ..FlowMetrics::default()
                        })
                {
                    return Err(invalid("source already routed").into());
                }
                let start =
                    usize::try_from(slot).map_err(|_| FlowDiskError::Limit("page slot"))? * ROW;
                bytes[start..start + ROW].copy_from_slice(&encode_record(record, extent)?);
            }
            file.append(&bytes, &mut meter)?;
        }
        if input
            .next()
            .transpose()
            .map_err(CreateError::Input)?
            .is_some()
        {
            return Err(invalid("long source").into());
        }
        Self::from_file(file, extent, meter).map_err(CreateError::Storage)
    }

    fn from_file(file: Scratch, extent: Extent, meter: Meter) -> Result<Self> {
        let mut fifo = VecDeque::new();
        fifo.try_reserve_exact(
            usize::try_from(meter.limits.cache_pages).map_err(|_| FlowDiskError::Limit("cache"))?,
        )
        .map_err(|_| FlowDiskError::Limit("cache allocation"))?;
        Ok(Self {
            path: file.path,
            extent,
            file: file.file,
            cache: BTreeMap::new(),
            fifo,
            meter,
        })
    }

    fn evict(&mut self) -> Result<()> {
        let (file, path, meter) = (&self.file, &self.path, &mut self.meter);
        evict(&mut self.cache, &mut self.fifo, |page, bytes| {
            write_at(file, path, page_offset(page), bytes, meter)
        })?;
        Ok(())
    }
    /// Reads one page and validates each of its records and its padding.
    fn load(&mut self, page: u64) -> Result<Box<[u8; PAGE]>> {
        let mut bytes = Box::new([0; PAGE]);
        read_at(
            &self.file,
            &self.path,
            page_offset(page),
            &mut bytes[..],
            &mut self.meter,
        )?;
        let (rows, padding) = bytes.as_chunks::<ROW>();
        for (raw, row) in (page * PER_PAGE..).zip(rows) {
            if raw < u64::from(self.extent.cells()) {
                decode_record(row, self.extent)?;
            } else if row.iter().any(|&b| b != 0) {
                return Err(invalid("unused record padding"));
            }
        }
        if padding.iter().any(|&b| b != 0) {
            return Err(invalid("page padding"));
        }
        Ok(bytes)
    }
    /// The page and row offset of a modeled cell.
    fn location(&self, at: CellIndex) -> Result<(u64, usize)> {
        if !self.extent.holds(at) {
            return Err(invalid("cell ordinal"));
        }
        let raw = u64::from(at.raw());
        let slot =
            usize::try_from(raw % PER_PAGE).map_err(|_| FlowDiskError::Limit("page slot"))?;
        Ok((raw / PER_PAGE, slot * ROW))
    }
    fn page(&mut self, page: u64) -> Result<&mut Page> {
        if !self.cache.contains_key(&page) {
            if self.cache.len()
                >= usize::try_from(self.meter.limits.cache_pages)
                    .map_err(|_| FlowDiskError::Limit("cache count"))?
            {
                self.evict()?;
            }
            let bytes = self.load(page)?;
            self.cache.insert(
                page,
                Page {
                    bytes,
                    dirty: false,
                },
            );
            self.fifo.push_back(page);
        }
        self.cache
            .get_mut(&page)
            .ok_or_else(|| invalid("loaded page"))
    }
    /// Persist every dirty page in canonical FIFO order; failures retain unflushed state.
    pub fn flush(&mut self) -> Result<()> {
        while !self.fifo.is_empty() {
            self.evict()?;
        }
        Ok(())
    }
}
fn page_offset(page: u64) -> u64 {
    HEADER as u64 + page * PAGE as u64
}

impl FlowStore for DiskFlowStore {
    type Error = FlowDiskError;
    fn extent(&self) -> Extent {
        self.extent
    }
    fn read(&mut self, at: CellIndex) -> Result<FlowRecord> {
        let extent = self.extent;
        let (page, start) = self.location(at)?;
        decode_record(&self.page(page)?.bytes[start..start + ROW], extent)
    }
    fn write(&mut self, at: CellIndex, record: FlowRecord) -> Result<()> {
        let (page, start) = self.location(at)?;
        let encoded = encode_record(record, self.extent)?;
        let page = self.page(page)?;
        page.bytes[start..start + ROW].copy_from_slice(&encoded);
        page.dirty = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
