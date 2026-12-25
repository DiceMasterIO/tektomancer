//! Canonical physical hierarchy from an accepted, sorted witnessed MST.
//!
//! Temporary binary joins are private fixed rows. Equal-height joins are
//! contracted before any public node is emitted; their outward witness is
//! transferred to the component that existed before the event. No event or
//! root-child vector is retained. The caller supplies paged scratch and sorting.
use super::routing::{anchor_key, CellIndex, Extent};
use super::saddles::{edge_key, Node, Saddle};
use tektomancer_core::formats::hydrology::{BasinNodeRow, TableSpan};
use tektomancer_core::hydrology::{BasinId, ReceivingAccount, SpillConnection};
use tektomancer_core::{GlobalCell, HeightMm};

mod pass;
mod rows;
mod stages;
use pass::Pass;
pub use rows::{
    BoundSpill, ElderDeath, ElderLink, Minimum, NodeRow, PendingSpill, Store, UnionRow, Witness,
};

const INTERNAL: u64 = 1 << 63;

/// Explicit logical-work admission, independent of physical disk I/O limits.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Maximum closed physical leaves admitted before scratch reservation.
    pub leaves: u64,
    /// Total attempted store operations; each is charged before it is called.
    pub store_operations: u64,
}
/// Successful work and emitted table sizes.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Work {
    /// Attempted fixed store operations.
    pub store_operations: u64,
    /// Accepted physical MST edges.
    pub edges: u64,
    /// Public child-ID rows.
    pub links: u64,
}
/// Invalid authority stream, bounded-resource failure, or backend failure.
#[derive(Debug, thiserror::Error)]
pub enum BuildError<E> {
    /// Scratch, input, output or witness resolver failed.
    #[error("hierarchy backend failed")]
    Backend(#[source] E),
    /// Accepted topology or a private indexed row is inconsistent.
    #[error("invalid hierarchy: {0}")]
    Invalid(&'static str),
    /// The predeclared count or work reservation was exhausted.
    #[error("hierarchy work reservation exhausted")]
    Limit,
}
type Result<T, E> = std::result::Result<T, BuildError<E>>;

/// Build the immutable physical hierarchy without owning world-sized vectors.
///
/// Inputs contain exactly `leaf_count` sorted final closed terminals and exactly
/// `leaf_count` accepted MST edges connecting them to Exterior. Edges have been
/// physically audited against final receiver ownership and are strictly sorted
/// by `(sill, packed left/right owner, canonical packed witnesses)`.
///
/// The resolver receives the final source ID and exact oriented witness. It
/// checks physical ownership and returns the real receiving account: closed
/// owner -> physical leaf, actual marine target -> Sea, dry transit target ->
/// its preallocated reach breakpoint. This builder never invents ReachIds.
///
/// # Errors
/// Fails on malformed streams, cycles, missing exterior connectivity, zero-depth
/// closed terminals, invalid callback geometry, backend errors or work limits.
pub fn build<S: Store>(
    extent: Extent,
    leaf_count: u64,
    minima: impl IntoIterator<Item = std::result::Result<Minimum, S::Error>>,
    edges: impl IntoIterator<Item = std::result::Result<Saddle, S::Error>>,
    store: &mut S,
    limits: Limits,
    mut resolve: impl FnMut(Witness) -> std::result::Result<BoundSpill, S::Error>,
) -> Result<Work, S::Error> {
    if leaf_count > limits.leaves || leaf_count > u64::from(extent.cells()) {
        return Err(BuildError::Limit);
    }
    let max_nodes = leaf_count.saturating_mul(2).saturating_sub(1);
    let mut p = Pass {
        store,
        extent,
        limits,
        work: Work::default(),
        leaves: leaf_count,
    };
    p.op(|s| s.reserve(leaf_count + 1, max_nodes))?;
    p.load(minima)?;
    let nodes = p.join(edges, max_nodes)?;
    p.retain(nodes)?;
    p.link(nodes)?;
    p.emit_nodes(nodes, &mut resolve)?;
    p.emit_elders(&mut resolve)?;
    Ok(p.work)
}
