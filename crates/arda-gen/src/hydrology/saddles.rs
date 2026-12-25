//! Stream real physical saddle candidates between final receiver owners.

use super::routing::{
    adjacent, CellIndex, CellRecord, Extent, OutletKind, Receiver, RoutingStore, DIRECTIONS,
};

/// A contracted topology node; Exterior is never a spatial endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Node {
    /// Immutable terminal of a closed physical depression.
    Closed(CellIndex),
    /// Common topology-only open receiver; actual witnesses remain distinct.
    Exterior,
}

/// One physical witness, oriented from the lesser topology node to the greater.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Saddle {
    /// Canonical lesser node; always a closed depression.
    pub left: Node,
    /// Canonical greater node, possibly Exterior.
    pub right: Node,
    /// Maximum physical endpoint height, or actual rim height for an outside spill.
    pub sill_mm: i32,
    /// Actual endpoint on the left node's dry catchment.
    pub from: CellIndex,
    /// Actual adjacent right endpoint, absent only for an outer-rim spill.
    pub to: Option<CellIndex>,
}

impl Saddle {
    /// Fixed 24-byte private row; owner ordinals are scoped by the file's extent.
    #[must_use]
    pub fn encode(self) -> [u8; 24] {
        let node = |n| match n {
            Node::Closed(at) => at.raw(),
            Node::Exterior => u32::MAX,
        };
        let mut row = [0; 24];
        row[..4].copy_from_slice(&node(self.left).to_le_bytes());
        row[4..8].copy_from_slice(&node(self.right).to_le_bytes());
        row[8..12].copy_from_slice(&self.sill_mm.to_le_bytes());
        row[12..16].copy_from_slice(&self.from.raw().to_le_bytes());
        row[16..20].copy_from_slice(&self.to.map_or(u32::MAX, CellIndex::raw).to_le_bytes());
        row
    }

    /// Decodes a row that is canonical in `extent`; see [`Self::is_canonical`].
    #[must_use]
    pub fn decode(row: [u8; 24], extent: Extent) -> Option<Self> {
        let raw = |i| u32::from_le_bytes([row[i], row[i + 1], row[i + 2], row[i + 3]]);
        let node = |v| {
            if v == u32::MAX {
                Some(Node::Exterior)
            } else {
                CellIndex::new(v, extent).map(Node::Closed)
            }
        };
        let saddle = Self {
            left: node(raw(0))?,
            right: node(raw(4))?,
            sill_mm: i32::from_le_bytes([row[8], row[9], row[10], row[11]]),
            from: CellIndex::new(raw(12), extent)?,
            to: match raw(16) {
                u32::MAX => None,
                to => Some(CellIndex::new(to, extent)?),
            },
        };
        (row[20..] == [0; 4] && saddle.is_canonical(extent)).then_some(saddle)
    }

    /// Whether the nodes are modeled and ordered, the endpoints adjacent, and an
    /// absent endpoint leaves through the rim. Source ownership and sill height
    /// are checked when generating the stream.
    #[must_use]
    pub fn is_canonical(self, extent: Extent) -> bool {
        let node = |n| match n {
            Node::Closed(at) => extent.holds(at),
            Node::Exterior => true,
        };
        let from = extent.cell(self.from);
        self.left < self.right
            && node(self.left)
            && node(self.right)
            && extent.holds(self.from)
            && match self.to {
                Some(to) => extent.holds(to) && adjacent(from, extent.cell(to)),
                None => self.right == Node::Exterior && extent.on_rim(from),
            }
    }
}

/// Unique canonical order of the accepted witnesses: physical sill, packed
/// owners, then packed endpoints; the exterior and an absent endpoint are last.
#[must_use]
pub fn edge_key(extent: Extent, edge: Saddle) -> (i32, u64, u64, u64, u64) {
    let node = |n| match n {
        Node::Closed(at) => extent.anchor_key(at),
        Node::Exterior => u64::MAX,
    };
    let from = extent.anchor_key(edge.from);
    let to = edge.to.map_or(u64::MAX, |at| extent.anchor_key(at));
    (
        edge.sill_mm,
        node(edge.left),
        node(edge.right),
        from.min(to),
        from.max(to),
    )
}

/// Logical scan ceilings; disk reads and output bytes have independent stage limits.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Coherent record reads attempted.
    pub reads: u64,
    /// Candidates submitted to the caller's bounded sink.
    pub candidates: u64,
}

/// Completed logical work; failed sink/read operations are not a successful scan.
#[derive(Debug, Default, Clone, Copy)]
pub struct Work {
    /// Record reads attempted after admission.
    pub reads: u64,
    /// Candidate writes attempted after admission.
    pub candidates: u64,
}

/// Input, backend, sink or declared work-limit failure; no partial result is final.
#[derive(Debug, thiserror::Error)]
pub enum ScanError<Storage, Output> {
    /// The routing backend failed.
    #[error("saddle scan routing storage failed")]
    Storage(#[source] Storage),
    /// The caller's candidate sink failed.
    #[error("saddle scan candidate output failed")]
    Output(#[source] Output),
    /// Selected work reservation is exhausted.
    #[error("saddle scan exhausted its work reservation")]
    WorkLimit,
    /// The previously resolved owner is absent or is not a terminal.
    #[error("saddle scan found invalid resolved ownership")]
    InvalidOwnership,
}

struct Pass<'a, S: RoutingStore> {
    store: &'a mut S,
    extent: Extent,
    limits: Limits,
    work: Work,
}
impl<S: RoutingStore> Pass<'_, S> {
    fn read<E>(&mut self, at: CellIndex) -> Result<CellRecord, ScanError<S::Error, E>> {
        if self.work.reads >= self.limits.reads {
            return Err(ScanError::WorkLimit);
        }
        self.work.reads += 1;
        self.store.read(at).map_err(ScanError::Storage)
    }
    fn node<E>(
        &mut self,
        at: CellIndex,
        record: CellRecord,
    ) -> Result<Node, ScanError<S::Error, E>> {
        let owner = record.owner().ok_or(ScanError::InvalidOwnership)?;
        let terminal = if owner == at {
            record
        } else {
            self.read(owner)?
        };
        if terminal.owner() != Some(owner) || terminal.height() > record.height() {
            return Err(ScanError::InvalidOwnership);
        }
        match terminal.receiver(self.extent, owner) {
            Some(Receiver::Stop(OutletKind::ClosedDepression)) if !terminal.is_marine() => {
                Ok(Node::Closed(owner))
            }
            Some(Receiver::Stop(OutletKind::MarineEntry | OutletKind::DomainExport)) => {
                Ok(Node::Exterior)
            }
            _ => Err(ScanError::InvalidOwnership),
        }
    }
    fn emit<E>(
        &mut self,
        sink: &mut impl FnMut(Saddle) -> Result<(), E>,
        edge: Saddle,
    ) -> Result<(), ScanError<S::Error, E>> {
        if self.work.candidates >= self.limits.candidates {
            return Err(ScanError::WorkLimit);
        }
        self.work.candidates += 1;
        sink(edge).map_err(ScanError::Output)
    }
}

/// Streams each actual undirected D8 adjacency once, plus closed-owner rim exits.
///
/// Candidates are not globally retained in memory. A sink may reduce node pairs
/// by `Saddle::key`, or reduce current component minima during a Boruvka replay.
/// Owner lookup uses the final dry receiver authority. A dry receiver pointing inward does not remove
/// a physical outward spill from a world-rim cell.
///
/// # Errors
/// Propagates backend/output failures, exhausted reservations, and invalid owners.
pub fn scan<S: RoutingStore, E>(
    store: &mut S,
    limits: Limits,
    mut sink: impl FnMut(Saddle) -> Result<(), E>,
) -> Result<Work, ScanError<S::Error, E>> {
    let extent = store.extent();
    let mut pass = Pass {
        store,
        extent,
        limits,
        work: Work::default(),
    };
    for at in extent.indices() {
        let record = pass.read(at)?;
        let node = pass.node(at, record)?;
        if matches!(node, Node::Closed(_)) && extent.on_rim(extent.cell(at)) {
            pass.emit(
                &mut sink,
                Saddle {
                    left: node,
                    right: Node::Exterior,
                    sill_mm: record.height(),
                    from: at,
                    to: None,
                },
            )?;
        }
        // The later half of the directions visits each undirected adjacency once.
        for direction in DIRECTIONS.len() / 2..DIRECTIONS.len() {
            let Some(other) = extent.neighbor(at, direction) else {
                continue;
            };
            let other_record = pass.read(other)?;
            let other_node = pass.node(other, other_record)?;
            if node == other_node {
                continue;
            }
            let (left, right, from, to) = if node < other_node {
                (node, other_node, at, other)
            } else {
                (other_node, node, other, at)
            };
            pass.emit(
                &mut sink,
                Saddle {
                    left,
                    right,
                    sill_mm: record.height().max(other_record.height()),
                    from,
                    to: Some(to),
                },
            )?;
        }
    }
    Ok(pass.work)
}
