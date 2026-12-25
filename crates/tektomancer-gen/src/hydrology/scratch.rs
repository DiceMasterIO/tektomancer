//! Private scratch files of the disk-backed hydrology stores.
//!
//! Every open, metadata read, seek and transfer is charged against its owner's
//! declared I/O ceilings before it is attempted, so a failed call stays
//! counted. Each owner reports a refusal or a failure as its own typed error.
//! Closing a file writes nothing: a failed page write surfaces once and is
//! never silently retried.
use std::{
    collections::{BTreeMap, VecDeque},
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

/// Bytes of one cached scratch page.
pub(crate) const PAGE: usize = 4096;
/// Cache allowance per page: its payload plus map and queue overhead.
pub(crate) const CACHE_CHARGE: u64 = 8192;

/// Reservation of one paged store, checked before it creates any file.
#[derive(Debug, Clone, Copy)]
pub struct DiskLimits {
    /// Cache and owned path allowance: 8192 bytes per resident page plus one
    /// transient page.
    pub cache_bytes: u64,
    /// Combined logical length of the store's private files, with padding.
    pub scratch_bytes: u64,
    /// Requested payload bytes, including initialization.
    pub io_bytes: u128,
    /// Seek, metadata and payload calls.
    pub io_operations: u64,
}
/// Private file I/O attempted so far; a failing call remains charged.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct IoWork {
    /// Requested payload bytes.
    pub bytes: u128,
    /// File opens, metadata reads, seeks and payload calls.
    pub operations: u64,
}

/// A private file call refused before it ran, or failed by the system.
#[derive(Debug)]
pub(crate) enum FileError {
    /// The named I/O ceiling would be exceeded; nothing was charged.
    Limit(&'static str),
    /// The charged call failed on this file.
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}
type Result<T> = std::result::Result<T, FileError>;

/// An owner's I/O ceilings with the work charged against them.
pub(crate) trait IoMeter {
    /// The byte ceiling, the operation ceiling and the work so far.
    fn account(&mut self) -> (u128, u64, &mut IoWork);
    /// Charges one call with `bytes` of payload.
    fn charge(&mut self, bytes: usize) -> Result<()> {
        let (max_bytes, max_operations, work) = self.account();
        let bytes = work
            .bytes
            .checked_add(bytes as u128)
            .filter(|&n| n <= max_bytes)
            .ok_or(FileError::Limit("I/O bytes"))?;
        let operations = work
            .operations
            .checked_add(1)
            .filter(|&n| n <= max_operations)
            .ok_or(FileError::Limit("I/O operations"))?;
        *work = IoWork { bytes, operations };
        Ok(())
    }
}
/// The meter of a store admitted with [`DiskLimits`].
pub(crate) struct DiskMeter {
    pub(crate) limits: DiskLimits,
    pub(crate) work: IoWork,
}
impl IoMeter for DiskMeter {
    fn account(&mut self) -> (u128, u64, &mut IoWork) {
        let limits = self.limits;
        (limits.io_bytes, limits.io_operations, &mut self.work)
    }
}

/// A private file and the path its failures name.
pub(crate) struct Scratch {
    pub(crate) file: File,
    pub(crate) path: PathBuf,
}
impl Scratch {
    fn with(path: PathBuf, options: &OpenOptions) -> Result<Self> {
        match options.open(&path) {
            Ok(file) => Ok(Self { file, path }),
            Err(source) => Err(FileError::Io { path, source }),
        }
    }
    /// Creates a file, refusing an existing one. The call itself is not charged.
    pub(crate) fn fresh(path: PathBuf) -> Result<Self> {
        let mut options = OpenOptions::new();
        Self::with(path, options.read(true).write(true).create_new(true))
    }
    /// [`Self::fresh`], charged as one operation.
    pub(crate) fn create(path: PathBuf, meter: &mut impl IoMeter) -> Result<Self> {
        meter.charge(0)?;
        Self::fresh(path)
    }
    /// Opens a completed file for reading, charged as one operation.
    pub(crate) fn open(path: PathBuf, meter: &mut impl IoMeter) -> Result<Self> {
        meter.charge(0)?;
        Self::with(path, OpenOptions::new().read(true))
    }
    pub(crate) fn length(&self, meter: &mut impl IoMeter) -> Result<u64> {
        meter.charge(0)?;
        let metadata = self.file.metadata().map_err(failed(&self.path))?;
        Ok(metadata.len())
    }
    pub(crate) fn read(&mut self, at: u64, b: &mut [u8], meter: &mut impl IoMeter) -> Result<()> {
        read_at(&self.file, &self.path, at, b, meter)
    }
    pub(crate) fn write(&mut self, at: u64, b: &[u8], meter: &mut impl IoMeter) -> Result<()> {
        write_at(&self.file, &self.path, at, b, meter)
    }
    /// Fills `b` from the current position, without a seek.
    pub(crate) fn read_next(&mut self, b: &mut [u8], meter: &mut impl IoMeter) -> Result<()> {
        meter.charge(b.len())?;
        self.file.read_exact(b).map_err(failed(&self.path))
    }
    /// Writes `b` at the current position, without a seek.
    pub(crate) fn append(&mut self, b: &[u8], meter: &mut impl IoMeter) -> Result<()> {
        meter.charge(b.len())?;
        self.file.write_all(b).map_err(failed(&self.path))
    }
}
fn failed(path: &Path) -> impl FnOnce(std::io::Error) -> FileError + '_ {
    |source| FileError::Io {
        path: path.to_path_buf(),
        source,
    }
}
/// Fills `b` from offset `at`: one charged seek, then one charged transfer.
pub(crate) fn read_at(
    mut file: &File,
    path: &Path,
    at: u64,
    b: &mut [u8],
    meter: &mut impl IoMeter,
) -> Result<()> {
    meter.charge(0)?;
    file.seek(SeekFrom::Start(at)).map_err(failed(path))?;
    meter.charge(b.len())?;
    file.read_exact(b).map_err(failed(path))
}
/// Writes `b` at offset `at`: one charged seek, then one charged transfer.
pub(crate) fn write_at(
    mut file: &File,
    path: &Path,
    at: u64,
    b: &[u8],
    meter: &mut impl IoMeter,
) -> Result<()> {
    meter.charge(0)?;
    file.seek(SeekFrom::Start(at)).map_err(failed(path))?;
    meter.charge(b.len())?;
    file.write_all(b).map_err(failed(path))
}

/// One resident page of a first-in first-out cache.
pub(crate) struct Page {
    pub(crate) bytes: Box<[u8; PAGE]>,
    pub(crate) dirty: bool,
}
/// Drops the oldest resident page, writing it back first if it is dirty. A
/// failed write keeps the page and its place in the queue.
pub(crate) fn evict<K: Copy + Ord>(
    cache: &mut BTreeMap<K, Page>,
    fifo: &mut VecDeque<K>,
    write: impl FnOnce(K, &[u8]) -> Result<()>,
) -> Result<()> {
    let Some(&key) = fifo.front() else {
        return Ok(());
    };
    if let Some(page) = cache.get(&key).filter(|page| page.dirty) {
        write(key, &page.bytes[..])?;
    }
    cache.remove(&key);
    fifo.pop_front();
    Ok(())
}

/// FNV-1a guards private rows against accidental corruption; it does not
/// authenticate them.
pub(crate) fn checksum(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf29ce484222325, |sum, &byte| {
        (sum ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}
