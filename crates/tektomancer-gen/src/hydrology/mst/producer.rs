//! Accepted physical MST from replayed final receiver-owned saddle witnesses.
use super::{
    accepted_sort::{AcceptedSorter, EdgeReader, SortError, SortLimits},
    hierarchy::Minimum,
    io::{self, IoWork, Meter, Scratch, StageError},
    routing::{CellIndex, Extent, OutletKind, Receiver, RoutingStore},
    saddles::{self, edge_key, Node, Saddle, ScanError},
    slots::{SlotStore, SlotWork},
};
use crate::hydrology::scratch::FileError;
use std::path::Path;

mod minimums;
pub use minimums::MinimumReader;
/// Whole-stage reservations; accepted sorting receives a checked partition.
#[derive(Debug, Clone, Copy)]
pub struct MstLimits {
    /// Maximum closed terminals admitted by the enclosing world.
    pub max_leaves: u64,
    /// Combined live ordinary RAM for cache, paths, fixed buffers and sorter.
    pub ram_bytes: u64,
    /// Combined producer and accepted-sort scratch lengths.
    pub scratch_bytes: u64,
    /// Requested producer+sorter I/O payload budget, including final readers.
    pub io_bytes: u128,
    /// Producer+sorter file-operation budget, including final readers.
    pub io_operations: u64,
    /// Number of resident64-slot pages; positive even for an empty closed set.
    pub cache_pages: u64,
    /// Bounded accepted-edge construction buffer size.
    pub sort_buffer_records: u64,
    /// Checked fixed-slot reads.
    pub slot_reads: u64,
    /// Checked fixed-slot writes.
    pub slot_writes: u64,
    /// Producer and sorter total explicit key comparisons.
    pub comparisons: u64,
    /// Actual routing record reads across counting, indexing and all saddle replays.
    pub routing_reads: u64,
    /// Candidate witnesses across all saddle replays.
    pub scan_candidates: u64,
}
/// Successful producer work; final reader work remains inspectable on each reader.
#[derive(Debug, Default, Clone, Copy)]
pub struct Work {
    /// Actual closed physical minima.
    pub leaves: u32,
    /// Completed Boruvka rounds.
    pub rounds: u8,
    /// Count/index/replay routing records read.
    pub routing_reads: u64,
    /// Actual saddle witnesses inspected across complete scans.
    pub scan_candidates: u64,
    /// Producer-only canonical edge comparisons, excluding sorter counters.
    pub comparisons: u64,
    /// Exact accepted physical edges, equal to leaves on success.
    pub accepted: u32,
    /// Producer fixed-slot accesses.
    pub slots: SlotWork,
    /// Producer private I/O before returning the two final streams.
    pub io: IoWork,
}
/// Typed failure from the routing authority, producer or accepted-edge sorter.
#[derive(Debug, thiserror::Error)]
pub enum MstError<R> {
    /// Caller-owned routing storage failed.
    #[error("MST routing backend failed")]
    Routing(#[source] R),
    /// Producer input, graph, budget or private I/O failed.
    #[error(transparent)]
    Stage(#[from] StageError),
    /// Accepted-edge sorting or its private I/O failed.
    #[error(transparent)]
    Sort(#[from] SortError),
}
impl<R> From<FileError> for MstError<R> {
    fn from(error: FileError) -> Self {
        Self::Stage(error.into())
    }
}
/// Two bounded final streams with their exact domain and successful build work.
/// Pass `&mut minima` and `&mut edges` to the later hierarchy builder after mapping
/// their typed errors into its backend error. No full minima/edge vector is loaded.
pub struct MstProduct {
    /// Indexed minima in stable packed-coordinate order.
    pub minima: MinimumReader,
    /// Canonically sorted exact accepted witnesses.
    pub edges: EdgeReader,
    /// Actual modeled extent.
    pub extent: Extent,
    /// Completed producer measurements.
    pub work: Work,
}
fn minimum_scan<S: RoutingStore>(
    routing: &mut S,
    limit: u64,
    work: &mut Work,
    mut sink: impl FnMut(Minimum) -> Result<(), StageError>,
) -> Result<u32, MstError<S::Error>> {
    let e = routing.extent();
    let mut count = 0_u32;
    for at in e.indices() {
        if work.routing_reads >= limit {
            return Err(StageError::Limit("routing reads").into());
        }
        work.routing_reads += 1;
        let r = routing.read(at).map_err(MstError::Routing)?;
        if r.owner().is_none() {
            return Err(StageError::Invalid("unresolved receiver owner").into());
        }
        match r
            .receiver(e, at)
            .ok_or(StageError::Invalid("unresolved receiver"))?
        {
            Receiver::Stop(OutletKind::ClosedDepression) => {
                if r.owner() != Some(at) || r.is_marine() {
                    return Err(StageError::Invalid("invalid closed terminal").into());
                }
                sink(Minimum {
                    at,
                    floor_mm: r.height(),
                })?;
                count = count
                    .checked_add(1)
                    .ok_or(StageError::Limit("minimum count"))?;
            }
            Receiver::Stop(OutletKind::MarineEntry) => {
                if !r.is_marine() || r.owner() != Some(at) {
                    return Err(StageError::Invalid("invalid marine terminal").into());
                }
            }
            Receiver::Stop(OutletKind::DomainExport) => {
                if r.is_marine() || r.owner() != Some(at) {
                    return Err(StageError::Invalid("invalid export terminal").into());
                }
            }
            Receiver::Cell(_) => {}
        }
    }
    Ok(count)
}
fn node(store: &mut SlotStore, n: Node) -> Result<u32, StageError> {
    match n {
        Node::Closed(at) => store.bind(at),
        Node::Exterior => Ok(store.count() - 1),
    }
}
fn offer(store: &mut SlotStore, e: Extent, edge: Saddle) -> Result<(), StageError> {
    if !edge.is_canonical(e) {
        return Err(StageError::Invalid("candidate witness"));
    }
    let a = node(store, edge.left)?;
    let b = node(store, edge.right)?;
    let a = store.read(a)?.frozen;
    let b = store.read(b)?.frozen;
    if a == b {
        return Ok(());
    }
    for root in [a, b] {
        let mut row = store.read(root)?;
        if row.frozen != root {
            return Err(StageError::Invalid("frozen root"));
        }
        let replace = if let Some(old) = row.best {
            store.compare()?;
            edge_key(e, edge) < edge_key(e, old)
        } else {
            true
        };
        if replace {
            row.best = Some(edge);
            store.write(root, row)?;
        }
    }
    Ok(())
}
fn finish_round(
    store: &mut SlotStore,
    accepted: &mut AcceptedSorter,
    work: &mut Work,
) -> Result<u32, MstError<std::convert::Infallible>> {
    for i in 0..store.count() {
        let r = store.read(i)?;
        if r.frozen == i && r.best.is_none() {
            return Err(StageError::Disconnected.into());
        }
    }
    let mut joined = 0_u32;
    for i in 0..store.count() {
        let r = store.read(i)?;
        if r.frozen != i {
            continue;
        }
        let edge = r.best.ok_or(StageError::Disconnected)?;
        let a = node(store, edge.left)?;
        let b = node(store, edge.right)?;
        let ra = store.read(a)?.frozen;
        let rb = store.read(b)?.frozen;
        let other = if ra == i {
            rb
        } else if rb == i {
            ra
        } else {
            return Err(StageError::Invalid("minimum edge leaves its component").into());
        };
        store.compare()?;
        if store.read(other)?.best == Some(edge) && other < i {
            continue;
        }
        if !store.join(a, b)? {
            return Err(StageError::Cycle.into());
        }
        accepted.push(edge)?;
        joined = joined
            .checked_add(1)
            .ok_or(StageError::Limit("accepted count"))?;
        work.accepted = work
            .accepted
            .checked_add(1)
            .ok_or(StageError::Limit("accepted count"))?;
    }
    Ok(joined)
}
/// What the producer keeps of the stage's reservations after the accepted sorter's share.
struct Partition {
    sort: SortLimits,
    meter: Meter,
    comparisons: u64,
}
fn partition<R>(
    directory: &Path,
    extent: Extent,
    leaves: u32,
    limits: &MstLimits,
    routing_reads: u64,
) -> Result<Partition, MstError<R>> {
    if limits
        .routing_reads
        .checked_sub(routing_reads)
        .is_none_or(|remaining| remaining < u64::from(extent.cells()))
    {
        return Err(StageError::Limit("minimum indexing reads").into());
    }
    let count = u64::from(leaves);
    let sort = SortLimits::required(directory, count, limits.sort_buffer_records)?;
    SlotStore::required_ram(directory, limits.cache_pages)?
        .checked_add(8192)
        .and_then(|n| n.checked_add(sort.ram_bytes))
        .filter(|&n| n <= limits.ram_bytes)
        .ok_or(StageError::Limit("RAM bytes"))?;
    let slots = leaves
        .checked_add(1)
        .ok_or(StageError::Limit("slot count"))?;
    SlotStore::required_bytes(slots)
        .checked_add(64 + count * 16)
        .and_then(|n| n.checked_add(sort.scratch_bytes))
        .filter(|&n| n <= limits.scratch_bytes)
        .ok_or(StageError::Limit("scratch bytes"))?;
    let io_bytes = limits
        .io_bytes
        .checked_sub(sort.io_bytes)
        .ok_or(StageError::Limit("sort I/O reservation"))?;
    let io_operations = limits
        .io_operations
        .checked_sub(sort.io_operations)
        .ok_or(StageError::Limit("sort I/O reservation"))?;
    let comparisons = limits
        .comparisons
        .checked_sub(sort.comparisons)
        .ok_or(StageError::Limit("sort comparison reservation"))?;
    // Includes both initial scans' table I/O, slot initialization and the complete
    // final minimum reader. Routing-authority reads have their independent limit.
    let pages = u64::from(slots).div_ceil(64);
    let initial_bytes = 256 + 48 * u128::from(count) + u128::from(pages) * 4096;
    let initial_operations = 12 + 2 * (2 * count.div_ceil(256) + count.div_ceil(64) + pages);
    if initial_bytes > io_bytes || initial_operations > io_operations {
        return Err(StageError::Limit("known minimum I/O reservation").into());
    }
    Ok(Partition {
        sort,
        meter: Meter::new(io_bytes, io_operations),
        comparisons,
    })
}
/// Streams the closed terminals, already counted once, into their indexed table.
fn write_minima<S: RoutingStore>(
    routing: &mut S,
    directory: &Path,
    limit: u64,
    work: &mut Work,
    meter: &mut Meter,
) -> Result<Scratch, MstError<S::Error>> {
    let mut file = Scratch::create(directory.join("mst-minima.rows"), meter)?;
    let header = io::header(routing.extent(), 0, u64::from(work.leaves), 16)?;
    file.write(0, &header, meter)?;
    let mut buffer = [0_u8; 4096];
    let mut buffered = 0;
    let mut at = 64;
    let actual = minimum_scan(routing, limit, work, |m| {
        buffer[buffered..buffered + 16].copy_from_slice(&io::minimum_bytes(m));
        buffered += 16;
        if buffered == buffer.len() {
            file.write(at, &buffer, meter)?;
            at += buffered as u64;
            buffered = 0;
        }
        Ok(())
    })?;
    if actual != work.leaves {
        return Err(StageError::Invalid("terminal authority changed while indexing").into());
    }
    if buffered > 0 {
        file.write(at, &buffer[..buffered], meter)?;
    }
    Ok(file)
}
/// Freezes the component labels, replays every saddle once and joins each
/// component along its minimum edge. Returns the accepted edge count.
fn round<S: RoutingStore>(
    routing: &mut S,
    slots: &mut SlotStore,
    sorter: &mut AcceptedSorter,
    limits: &MstLimits,
    work: &mut Work,
) -> Result<u32, MstError<S::Error>> {
    for i in 0..slots.count() {
        let root = slots.root(i)?;
        let mut r = slots.read(i)?;
        r.frozen = root;
        r.best = None;
        slots.write(i, r)?;
    }
    let remaining = saddles::Limits {
        reads: limits
            .routing_reads
            .checked_sub(work.routing_reads)
            .ok_or(StageError::Limit("routing reads"))?,
        candidates: limits
            .scan_candidates
            .checked_sub(work.scan_candidates)
            .ok_or(StageError::Limit("candidate count"))?,
    };
    let extent = routing.extent();
    let scan =
        saddles::scan(routing, remaining, |edge| offer(slots, extent, edge)).map_err(|error| {
            match error {
                ScanError::Storage(e) => MstError::Routing(e),
                ScanError::Output(e) => MstError::Stage(e),
                ScanError::WorkLimit => StageError::Limit("saddle scan").into(),
                ScanError::InvalidOwnership => StageError::Invalid("saddle ownership").into(),
            }
        })?;
    work.routing_reads = work
        .routing_reads
        .checked_add(scan.reads)
        .ok_or(StageError::Limit("routing reads"))?;
    work.scan_candidates = work
        .scan_candidates
        .checked_add(scan.candidates)
        .ok_or(StageError::Limit("candidate count"))?;
    match finish_round(slots, sorter, work) {
        Ok(joined) => Ok(joined),
        Err(MstError::Routing(never)) => match never {},
        Err(MstError::Stage(e)) => Err(e.into()),
        Err(MstError::Sort(e)) => Err(e.into()),
    }
}
/// Produce the canonical accepted physical MST without retaining candidate edges.
///
/// Count actual terminals first, read-only; then admit every live RAM/scratch
/// reservation before file creation. Component labels remain frozen throughout
/// each complete real saddle scan. The unique edge key agrees with hierarchy.
///
/// # Errors
/// Fails on unresolved/malformed input, unknown owners, disconnected/cyclic
/// components, exhausted declared resources, routing errors and private I/O.
pub fn produce<S: RoutingStore>(
    routing: &mut S,
    directory: &Path,
    limits: MstLimits,
) -> Result<MstProduct, MstError<S::Error>> {
    let extent = routing.extent();
    let mut work = Work::default();
    let leaves = minimum_scan(routing, limits.routing_reads, &mut work, |_| Ok(()))?;
    work.leaves = leaves;
    if u64::from(leaves) > limits.max_leaves {
        return Err(StageError::ClosedLeafLimit {
            observed: leaves,
            limit: limits.max_leaves,
        }
        .into());
    }
    let Partition {
        sort,
        mut meter,
        comparisons,
    } = partition(directory, extent, leaves, &limits, work.routing_reads)?;
    let mut minima = write_minima(
        routing,
        directory,
        limits.routing_reads,
        &mut work,
        &mut meter,
    )?;
    let mut slots = SlotStore::create(
        directory,
        extent,
        leaves,
        &mut minima,
        meter,
        super::slots::Limits {
            cache_pages: limits.cache_pages,
            reads: limits.slot_reads,
            writes: limits.slot_writes,
            comparisons,
        },
    )?;
    let mut sorter = AcceptedSorter::create(directory, extent, u64::from(leaves), sort)?;
    let mut components = slots.count();
    while components > 1 {
        if work.rounds >= 32 {
            return Err(StageError::Invalid("Boruvka round bound").into());
        }
        let joined = round(routing, &mut slots, &mut sorter, &limits, &mut work)?;
        let after = components
            .checked_sub(joined)
            .ok_or(StageError::Invalid("component count"))?;
        if after == 0 || after > components / 2 {
            return Err(StageError::Invalid("Boruvka halving invariant").into());
        }
        components = after;
        work.rounds += 1;
    }
    if work.accepted != leaves {
        return Err(StageError::Invalid("accepted MST count").into());
    }
    work.slots = slots.work();
    work.comparisons = work.slots.comparisons;
    let meter = slots.finish()?;
    let edges = sorter.finish()?;
    let minima = MinimumReader::new(minima, extent, leaves, meter, work.comparisons, comparisons)?;
    work.io = minima.io_work();
    Ok(MstProduct {
        minima,
        edges,
        extent,
        work,
    })
}
