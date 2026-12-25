//! Connected marine membership on actual prepared terrain before receiver routing.
//!
//! The sea is the D8 component of cells at or below zero connected to the actual
//! modeled outer rim. Enclosed negative depressions remain nonmarine. This pass
//! uses the existing paged records and frontier tape, with no new full-grid mask.
#![deny(missing_docs)]

use super::routing::{CellIndex, CellRecord, Extent, RoutingStore, Tape};

/// Explicit logical work ceilings; the backend meters physical I/O separately.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Kernel record reads, excluding the backend's checked marking read.
    pub reads: u64,
    /// Fresh record marks; each performs one additional backend validation read.
    pub marks: u64,
    /// Frontier entries appended and consumed, counted separately per operation.
    pub tape_operations: u64,
}
impl Limits {
    /// Conservative linear bounds: N validation + rim + 8N neighbor reads,
    /// at most N marks and 2N frontier operations.
    #[must_use]
    pub fn for_extent(extent: Extent) -> Self {
        let n = u64::from(extent.cells());
        Self {
            reads: 10 * n,
            marks: n,
            tape_operations: 2 * n,
        }
    }
}

/// Successful logical work, independent of cache size and physical disk costs.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Work {
    /// Kernel coherent record reads.
    pub reads: u64,
    /// Cells marked marine; also the exact resulting marine cell count.
    pub marine_cells: u64,
    /// Frontier appends plus reads.
    pub tape_operations: u64,
}

/// A failed pass leaves private scratch that must not be published or reused.
#[derive(Debug, thiserror::Error)]
pub enum OceanError<E> {
    /// Underlying scratch read, marking, or tape operation failed.
    #[error("ocean scratch failed")]
    Storage(#[source] E),
    /// The caller's declared logical work allowance was exhausted.
    #[error("ocean work reservation exhausted")]
    Limit,
    /// Input already contains routing state or an unverified marine mask.
    #[error("ocean input is not fresh unclassified terrain")]
    InvalidPrepared,
}

struct Pass<'a, S: RoutingStore> {
    store: &'a mut S,
    limits: Limits,
    work: Work,
}
impl<S: RoutingStore> Pass<'_, S> {
    fn read(&mut self, at: CellIndex) -> Result<CellRecord, OceanError<S::Error>> {
        if self.work.reads >= self.limits.reads {
            return Err(OceanError::Limit);
        }
        self.work.reads += 1;
        self.store.read(at).map_err(OceanError::Storage)
    }
    fn discover(&mut self, at: CellIndex) -> Result<(), OceanError<S::Error>> {
        let record = self.read(at)?;
        if record.height() > 0 || record.is_marine() {
            return Ok(());
        }
        if self.work.marine_cells >= self.limits.marks {
            return Err(OceanError::Limit);
        }
        self.work.marine_cells += 1;
        self.store.mark_marine(at).map_err(OceanError::Storage)?;
        self.tape_op()?;
        self.store
            .push(Tape::Frontier, at)
            .map_err(OceanError::Storage)
    }
    fn tape_op(&mut self) -> Result<(), OceanError<S::Error>> {
        if self.work.tape_operations >= self.limits.tape_operations {
            return Err(OceanError::Limit);
        }
        self.work.tape_operations += 1;
        Ok(())
    }
}

/// Solves fine marine connectivity and leaves fresh routing records with a final
/// marine bit. Physical height, plateau rank and ownership remain unchanged.
///
/// All N records are validated before changing any record or clearing a tape.
/// The pass refuses pre-seeded marine flags, so disconnected negative terrain
/// cannot inherit an erroneous coarse ocean classification. After success the
/// frontier is empty and routing can reuse both tapes. A failed pass aborts the
/// private generation transaction; retry requires fresh scratch.
///
/// # Errors
/// Returns invalid prepared input, exhausted logical work, or the original
/// backend error. It never supplies a partial marine mask as a solved result.
pub fn connect<S: RoutingStore>(
    store: &mut S,
    limits: Limits,
) -> Result<Work, OceanError<S::Error>> {
    let extent = store.extent();
    let mut pass = Pass {
        store,
        limits,
        work: Work::default(),
    };
    for at in extent.indices() {
        let r = pass.read(at)?;
        if r != CellRecord::prepared(r.height(), false) {
            return Err(OceanError::InvalidPrepared);
        }
    }
    pass.store
        .clear(Tape::Frontier)
        .map_err(OceanError::Storage)?;
    // Visit each actual rim cell once, including one-cell-wide/tall rectangles.
    for at in extent.indices() {
        if extent.on_rim(extent.cell(at)) {
            pass.discover(at)?;
        }
    }
    let mut head = 0;
    while head < pass.store.len(Tape::Frontier) {
        pass.tape_op()?;
        let at = pass
            .store
            .get(Tape::Frontier, head)
            .map_err(OceanError::Storage)?;
        head += 1;
        for neighbor in extent.neighbors(at) {
            pass.discover(neighbor)?;
        }
    }
    pass.store
        .clear(Tape::Frontier)
        .map_err(OceanError::Storage)?;
    Ok(pass.work)
}
