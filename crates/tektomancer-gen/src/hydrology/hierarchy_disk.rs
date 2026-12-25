//! Paged private hierarchy Store with explicit rows and failure-preserving writes.
use super::{
    hierarchy::{ElderLink, NodeRow, Store, UnionRow},
    private_rows::{self, RowError, ELDER_BYTES, NODE_BYTES, UNION_BYTES},
    routing::Extent,
    scratch::{checksum, evict, DiskMeter, FileError, Page, Scratch, CACHE_CHARGE, PAGE},
};
use crate::orchestrator::child_links::{ChildError, DiskChildLinks};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
};
use tektomancer_core::{
    formats::hydrology::{decode_record, encode_record, BasinNodeRow, TableSpan},
    hydrology::BasinId,
};
mod store;
// Reservations and counters cover these files and their cache; the child sorter
// reports its own.
pub use super::scratch::{DiskLimits, IoWork as DiskWork};

const HEADER: u64 = 64;
const BASIN_BYTES: usize = 76;
/// Checked record, reservation, child-sort or actual filesystem failure.
#[derive(Debug, thiserror::Error)]
pub enum DiskError {
    /// Invalid lifecycle, index, header or table order.
    #[error("invalid hierarchy scratch: {0}")]
    Invalid(&'static str),
    /// A declared resource reservation was exhausted.
    #[error("hierarchy scratch exceeded {0}")]
    Limit(&'static str),
    /// Explicit private row failed schema or integrity validation.
    #[error(transparent)]
    Row(#[from] RowError),
    /// External child sorting/index lookup failed.
    #[error(transparent)]
    Child(#[from] ChildError),
    /// Actual operation failed on this private file.
    #[error("hierarchy I/O on {path}: {source}")]
    Io {
        /// Private file path.
        path: PathBuf,
        /// Underlying operating-system failure.
        #[source]
        source: std::io::Error,
    },
}
type Result<T> = std::result::Result<T, DiskError>;
impl From<FileError> for DiskError {
    fn from(error: FileError) -> Self {
        match error {
            FileError::Limit(resource) => Self::Limit(resource),
            FileError::Io { path, source } => Self::Io { path, source },
        }
    }
}
/// Row width of the four tables, in file order: unions, nodes, basins, elders.
const ROW_BYTES: [usize; 4] = [UNION_BYTES, NODE_BYTES, BASIN_BYTES, ELDER_BYTES];
/// Rows per page of the union or node table.
fn slots(kind: usize) -> u64 {
    (PAGE / ROW_BYTES[kind]) as u64
}
fn pages(rows: u64, kind: usize) -> u64 {
    rows.div_ceil(slots(kind))
}
fn header(e: Extent, kind: usize, count: u64) -> [u8; 64] {
    let word = |n: usize| (n as u64).to_le_bytes();
    let mut h = [0; 64];
    h[..8].copy_from_slice(b"ARDAHSP1");
    h[8] = word(kind)[0];
    h[16..24].copy_from_slice(&count.to_le_bytes());
    h[24..28].copy_from_slice(&word(ROW_BYTES[kind])[..4]);
    h[28..32].copy_from_slice(&word(PAGE)[..4]);
    h[32..36].copy_from_slice(&e.width().to_le_bytes());
    h[36..40].copy_from_slice(&e.height().to_le_bytes());
    let sum = checksum(&h[..56]);
    h[56..].copy_from_slice(&sum.to_le_bytes());
    h
}
fn reserved(files: &mut Option<[Scratch; 4]>) -> Result<&mut [Scratch; 4]> {
    files.as_mut().ok_or(DiskError::Invalid("not reserved"))
}
/// Two paged scratch tables plus streamed checked containment/elder outputs.
///
/// The concrete child sorter is passed by its caller after whole-stage admission.
/// Its storage/resources remain independent. No file is created by `new`.
/// Call `finish` explicitly before exposing output; Drop never swallows flush errors.
pub struct DiskHierarchyStore {
    directory: PathBuf,
    extent: Extent,
    meter: DiskMeter,
    children: DiskChildLinks,
    files: Option<[Scratch; 4]>,
    unions: u64,
    nodes: u64,
    capacity: usize,
    cache: BTreeMap<(usize, u64), Page>,
    fifo: VecDeque<(usize, u64)>,
    emitted_nodes: u64,
    emitted_elders: u64,
    last_node: Option<u64>,
    last_elder: Option<u64>,
    finished: bool,
    children_finished: bool,
    child_count: u64,
    emitted_child_count: u64,
}
impl DiskHierarchyStore {
    /// Construct a file-free adapter with a pre-created independently admitted child sorter.
    pub fn new(
        directory: &Path,
        extent: Extent,
        limits: DiskLimits,
        children: DiskChildLinks,
    ) -> Result<Self> {
        if limits.cache_bytes < Self::cache_required(directory, 1)? {
            return Err(DiskError::Limit("cache/path bytes"));
        }
        Ok(Self {
            directory: directory.to_path_buf(),
            extent,
            meter: DiskMeter {
                limits,
                work: DiskWork::default(),
            },
            children,
            files: None,
            unions: 0,
            nodes: 0,
            capacity: 0,
            cache: BTreeMap::new(),
            fifo: VecDeque::new(),
            emitted_nodes: 0,
            emitted_elders: 0,
            last_node: None,
            last_elder: None,
            finished: false,
            children_finished: false,
            child_count: 0,
            emitted_child_count: 0,
        })
    }
    fn path_charge(directory: &Path) -> Result<u64> {
        // Base path plus four file paths, doubled for path growth and one error
        // payload; the fixed suffix/separator allowance exceeds all four names.
        u64::try_from(directory.as_os_str().len())
            .ok()
            .and_then(|n| n.checked_mul(5))
            .and_then(|n| n.checked_add(128))
            .and_then(|n| n.checked_mul(2))
            .ok_or(DiskError::Limit("path bytes"))
    }
    /// Cache plus actual owned path admission; one transient page is included.
    pub fn cache_required(directory: &Path, cached_pages: u64) -> Result<u64> {
        if cached_pages == 0 {
            return Err(DiskError::Limit("cache pages"));
        }
        cached_pages
            .checked_add(1)
            .and_then(|n| n.checked_mul(CACHE_CHARGE))
            .and_then(|n| n.checked_add(Self::path_charge(directory).ok()?))
            .ok_or(DiskError::Limit("cache/path bytes"))
    }
    /// Required maximum physical file lengths, including page padding and all output rows.
    pub fn required_bytes(unions: u64, nodes: u64) -> Result<u64> {
        if unions == 0 {
            return Err(DiskError::Invalid("missing Exterior union row"));
        }
        let p = pages(unions, 0)
            .checked_add(pages(nodes, 1))
            .ok_or(DiskError::Limit("scratch bytes"))?;
        HEADER
            .checked_mul(4)
            .and_then(|v| v.checked_add(p.checked_mul(PAGE as u64)?))
            .and_then(|v| v.checked_add(nodes.checked_mul(BASIN_BYTES as u64)?))
            .and_then(|v| v.checked_add((unions - 1).checked_mul(ELDER_BYTES as u64)?))
            .ok_or(DiskError::Limit("scratch bytes"))
    }
    fn active(&self) -> Result<()> {
        if self.files.is_none() {
            Err(DiskError::Invalid("not reserved"))
        } else if self.finished {
            Err(DiskError::Invalid("already finished"))
        } else {
            Ok(())
        }
    }
    fn count(&self, kind: usize) -> u64 {
        if kind == 0 {
            self.unions
        } else {
            self.nodes
        }
    }
    fn evict(&mut self) -> Result<()> {
        let (files, meter) = (reserved(&mut self.files)?, &mut self.meter);
        evict(&mut self.cache, &mut self.fifo, |(kind, page), bytes| {
            files[kind].write(HEADER + page * PAGE as u64, bytes, meter)
        })?;
        Ok(())
    }
    /// Reads one page and validates its table and every initialized row.
    fn load(&mut self, (kind, page): (usize, u64)) -> Result<Box<[u8; PAGE]>> {
        let count = self.count(kind);
        let file = &mut reserved(&mut self.files)?[kind];
        let mut bytes = Box::new([0; PAGE]);
        let mut h = [0; 64];
        file.read(0, &mut h, &mut self.meter)?;
        if h != header(self.extent, kind, count) {
            return Err(DiskError::Invalid("scratch header"));
        }
        file.read(HEADER + page * PAGE as u64, &mut bytes[..], &mut self.meter)?;
        if file.length(&mut self.meter)? != HEADER + pages(count, kind) * PAGE as u64 {
            return Err(DiskError::Invalid("scratch file length"));
        }
        let mut rows = bytes.chunks_exact(ROW_BYTES[kind]);
        for (at, row) in (page * slots(kind)..).zip(&mut rows) {
            if row.iter().all(|&v| v == 0) {
                continue;
            }
            if at >= count {
                return Err(DiskError::Invalid("nonzero page padding"));
            }
            if kind == 0 {
                private_rows::decode_union(row, self.extent, at, self.unions, self.nodes)?;
            } else {
                private_rows::decode_node(row, self.extent, at, self.unions - 1, self.nodes)?;
            }
        }
        if rows.remainder().iter().any(|&b| b != 0) {
            return Err(DiskError::Invalid("page tail padding"));
        }
        Ok(bytes)
    }
    /// The resident page holding one union or node row, and the row's offset.
    fn slot(&mut self, kind: usize, at: u64) -> Result<(&mut Page, usize)> {
        self.active()?;
        if at >= self.count(kind) {
            return Err(DiskError::Invalid("record index"));
        }
        let key = (kind, at / slots(kind));
        let offset = usize::try_from(at % slots(kind))
            .map_err(|_| DiskError::Invalid("slot index"))?
            * ROW_BYTES[kind];
        if !self.cache.contains_key(&key) {
            if self.cache.len() == self.capacity {
                self.evict()?;
            }
            let bytes = self.load(key)?;
            self.cache.insert(
                key,
                Page {
                    bytes,
                    dirty: false,
                },
            );
            self.fifo.push_back(key);
        }
        let page = self.cache.get_mut(&key);
        Ok((page.ok_or(DiskError::Invalid("cache entry"))?, offset))
    }
    fn read_slot<const N: usize>(&mut self, kind: usize, at: u64) -> Result<[u8; N]> {
        let (page, offset) = self.slot(kind, at)?;
        page.bytes[offset..offset + N]
            .try_into()
            .map_err(|_| DiskError::Invalid("slot width"))
    }
    fn put_slot(&mut self, kind: usize, at: u64, b: &[u8]) -> Result<()> {
        let (page, offset) = self.slot(kind, at)?;
        page.bytes[offset..offset + b.len()].copy_from_slice(b);
        page.dirty = true;
        Ok(())
    }
    /// Flush in FIFO order; dirty pages remain readable after any failed write.
    pub fn flush(&mut self) -> Result<()> {
        self.active()?;
        while !self.fifo.is_empty() {
            self.evict()?;
        }
        Ok(())
    }
    /// Finalize headers only after all elder rows and dirty scratch writes succeed.
    pub fn finish(&mut self) -> Result<()> {
        self.active()?;
        if !self.children_finished
            || self.emitted_elders != self.unions - 1
            || self.emitted_nodes < self.unions - 1
            || self.emitted_child_count != self.child_count
        {
            return Err(DiskError::Invalid("incomplete elder output"));
        }
        self.flush()?;
        let f = reserved(&mut self.files)?;
        if f[2].length(&mut self.meter)? != HEADER + self.emitted_nodes * BASIN_BYTES as u64
            || f[3].length(&mut self.meter)? != HEADER + self.emitted_elders * ELDER_BYTES as u64
        {
            return Err(DiskError::Invalid("output file length"));
        }
        for (kind, count) in [(2, self.emitted_nodes), (3, self.emitted_elders)] {
            f[kind].write(0, &header(self.extent, kind, count), &mut self.meter)?;
        }
        self.finished = true;
        Ok(())
    }
    /// Number of complete public containment rows; usable only after finish.
    pub fn output_counts(&self) -> Result<(u64, u64)> {
        if !self.finished {
            return Err(DiskError::Invalid("unfinished output"));
        }
        Ok((self.emitted_nodes, self.emitted_elders))
    }
    fn output<const N: usize>(&mut self, kind: usize, at: u64, count: u64) -> Result<[u8; N]> {
        if !self.finished || at >= count {
            return Err(DiskError::Invalid("output index/state"));
        }
        let file = &mut reserved(&mut self.files)?[kind];
        let mut h = [0; 64];
        file.read(0, &mut h, &mut self.meter)?;
        if h != header(self.extent, kind, count) {
            return Err(DiskError::Invalid("output header"));
        }
        if file.length(&mut self.meter)? != HEADER + count * N as u64 {
            return Err(DiskError::Invalid("output file length"));
        }
        let mut b = [0; N];
        file.read(HEADER + at * N as u64, &mut b, &mut self.meter)?;
        Ok(b)
    }
    /// Exact finalized private table paths for a bounded sequential consumer.
    /// Each starts with the validated 64-byte private header; remaining rows have
    /// the published fixed widths. No directory enumeration or whole-table load.
    pub fn output_paths(&self) -> Result<(&Path, &Path)> {
        self.output_counts()?;
        let f = self
            .files
            .as_ref()
            .ok_or(DiskError::Invalid("not reserved"))?;
        Ok((&f[2].path, &f[3].path))
    }
    /// Read one checked finalized containment row without loading its whole table.
    pub fn output_node(&mut self, at: u64) -> Result<BasinNodeRow> {
        let b = self.output::<BASIN_BYTES>(2, at, self.emitted_nodes)?;
        decode_record(&b).map_err(|_| DiskError::Invalid("public basin row"))
    }
}
