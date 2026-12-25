//! Bounded annual adjacency from retained physical rows and the accepted witnessed MST.
use super::annual::{AnnualDestination, AnnualJoin, AnnualNode};
use super::routing::{anchor_key, CellIndex, Extent};
use super::saddles::{edge_key, Node, Saddle};
use super::witness_binding::{BindingError, BreakpointRegistry, Destination};
use tektomancer_core::formats::hydrology::BasinNodeRow;
use tektomancer_core::hydrology::{BasinId, Litres};
use tektomancer_core::HeightMm;

/// Exact table counts and live adapter reservation; input-reader I/O is separate.
#[derive(Debug, Clone, Copy)]
pub struct TopologyLimits {
    /// Exact retained row count.
    pub nodes: u64,
    /// Exact immutable terminal count, also the accepted MST edge count.
    pub leaves: u64,
    /// Includes nodes, joins, borrowed children and transient indexed working arrays.
    pub ram_bytes: u64,
    /// Attempted iterator reads, row visits, key comparisons and ancestry/union steps.
    pub operations: u64,
}
/// Complete topology for the caller's subsequent physical-cell source/band aggregation.
pub struct AnnualTopology {
    /// Canonical IDs, existing child spans; all band/source fields start at zero.
    pub nodes: Vec<AnnualNode>,
    /// Accepted connections, ordered by the immutable canonical MST ordinal.
    pub joins: Vec<AnnualJoin>,
    /// Attempted counted work.
    pub operations: u64,
}
/// No partial output is published after failure.
#[derive(Debug, thiserror::Error)]
pub enum TopologyError<E> {
    /// An admitted input reader failed.
    #[error("annual topology input failed")]
    Input(#[source] E),
    /// A physical receiving account is missing from the checked witness registry.
    #[error("annual topology destination failed")]
    Binding(#[source] BindingError<E>),
    /// The two immutable authority tables disagree.
    #[error("invalid annual topology: {0}")]
    Invalid(&'static str),
    /// Count, allocation, arithmetic or logical-work reservation failed.
    #[error("annual topology resource limit")]
    Limit,
}
type Result<T, E> = std::result::Result<T, TopologyError<E>>;
/// Conservative live payload bound, including transient working arrays and allocator allowance.
#[must_use]
pub fn required_ram(nodes: u64) -> Option<u64> {
    nodes.checked_mul(1024)?.checked_add(4096)
}
struct Meter {
    used: u64,
    maximum: u64,
}
impl Meter {
    fn tick<E>(&mut self) -> Result<(), E> {
        if self.used >= self.maximum {
            return Err(TopologyError::Limit);
        }
        self.used += 1;
        Ok(())
    }
}
fn reserve<T, E>(n: usize) -> Result<Vec<T>, E> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| TopologyError::Limit)?;
    Ok(v)
}
fn filled<T: Clone, E>(n: usize, value: T) -> Result<Vec<T>, E> {
    let mut v = reserve(n)?;
    v.resize(n, value);
    Ok(v)
}
fn union_root<E>(mut at: usize, union: &mut [usize], meter: &mut Meter) -> Result<usize, E> {
    loop {
        meter.tick()?;
        if union[at] == at {
            return Ok(at);
        }
        union[at] = union[union[at]];
        at = union[at];
    }
}

/// Convert canonical retained rows and replay the exact physically audited accepted edges.
///
/// `children` is the already checked canonical global child table. Readers must
/// share the supplied error type and retain their own byte/I/O reservations.
/// Accepted edges are the unchanged sorter output, not a new candidate scan.
/// Root destinations preserve real physical dry junctions through the binder.
/// Source and band aggregation runs only after this function succeeds.
///
/// # Errors
/// Rejects malformed counts, identities, spans, capacity, parents, join cycles,
/// unknown endpoints, incomplete join trees, failed inputs and exhausted caps.
pub fn adapt<E>(
    extent: Extent,
    rows: impl IntoIterator<Item = std::result::Result<BasinNodeRow, E>>,
    children: &[BasinId],
    edges: impl IntoIterator<Item = std::result::Result<Saddle, E>>,
    registry: &BreakpointRegistry,
    limits: TopologyLimits,
) -> Result<AnnualTopology, E> {
    if limits.leaves > limits.nodes
        || limits.leaves > u64::from(extent.cells())
        || limits.nodes > limits.leaves.saturating_mul(2).saturating_sub(1)
        || required_ram(limits.nodes).is_none_or(|n| n > limits.ram_bytes)
    {
        return Err(TopologyError::Limit);
    }
    let n = usize::try_from(limits.nodes).map_err(|_| TopologyError::Limit)?;
    if children.len() > n {
        return Err(TopologyError::Invalid("child count"));
    }
    let mut adapter = Adapter {
        extent,
        children,
        nodes: reserve(n)?,
        parents: Vec::new(),
        meter: Meter {
            used: 0,
            maximum: limits.operations,
        },
    };
    adapter.read(n, rows, registry)?;
    adapter.check_tree(limits.leaves)?;
    let joins = adapter.replay(edges, limits.leaves)?;
    Ok(AnnualTopology {
        nodes: adapter.nodes,
        joins,
        operations: adapter.meter.used,
    })
}

struct Adapter<'a> {
    extent: Extent,
    children: &'a [BasinId],
    nodes: Vec<AnnualNode>,
    parents: Vec<Option<usize>>,
    meter: Meter,
}
impl Adapter<'_> {
    fn index<E>(&mut self, id: BasinId) -> Result<usize, E> {
        let (mut lo, mut hi) = (0, self.nodes.len());
        while lo < hi {
            self.meter.tick()?;
            let mid = lo + (hi - lo) / 2;
            match self.nodes[mid].id.cmp(&id) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Ok(mid),
            }
        }
        Err(TopologyError::Invalid("unknown physical basin"))
    }
    fn sill<E>(&self, at: usize, missing: &'static str) -> Result<HeightMm, E> {
        let spill = self.nodes[at].spill;
        Ok(spill.ok_or(TopologyError::Invalid(missing))?.sill)
    }
    /// Reads exactly `n` retained rows and binds every root's destination.
    fn read<E>(
        &mut self,
        n: usize,
        rows: impl IntoIterator<Item = std::result::Result<BasinNodeRow, E>>,
        registry: &BreakpointRegistry,
    ) -> Result<(), E> {
        let mut rows = rows.into_iter();
        loop {
            self.meter.tick()?;
            let Some(row) = rows.next() else { break };
            let r = row.map_err(TopologyError::Input)?;
            if self.nodes.len() == n || self.nodes.last().is_some_and(|v| v.id >= r.id) {
                return Err(TopologyError::Invalid("node count/order"));
            }
            let start = usize::try_from(r.children.offset).map_err(|_| TopologyError::Limit)?;
            let count = usize::try_from(r.children.count).map_err(|_| TopologyError::Limit)?;
            let end = start.checked_add(count).ok_or(TopologyError::Limit)?;
            if end > self.children.len() || (count == 0 && start != 0) || count == 1 {
                return Err(TopologyError::Invalid("child span"));
            }
            let spill = r
                .spill
                .ok_or(TopologyError::Invalid("missing physical spill"))?;
            if !self.extent.contains(r.anchor)
                || (count == 0 && r.id.0 != anchor_key(r.anchor))
                || (count != 0 && r.id.0 >> 63 != 1)
            {
                return Err(TopologyError::Invalid("node identity/anchor"));
            }
            let destination = if r.parent.is_none() {
                Some(
                    match registry
                        .destination(spill.receiving)
                        .map_err(TopologyError::Binding)?
                    {
                        Destination::Basin(id) => AnnualDestination::Basin(id),
                        Destination::Sea => AnnualDestination::Sea,
                        Destination::DomainExport => AnnualDestination::DomainExport,
                    },
                )
            } else {
                None
            };
            self.nodes.push(AnnualNode {
                id: r.id,
                parent: r.parent,
                floor: r.floor,
                birth: r.floor,
                spill: Some(spill),
                destination,
                children: start..end,
                bands: 0..0,
                local_runoff: Litres(0),
                local_precipitation: Litres(0),
                local_land_loss: Litres(0),
            });
        }
        if self.nodes.len() != n {
            return Err(TopologyError::Invalid("missing rows"));
        }
        Ok(())
    }
    /// Checks that parents and child spans agree, and sets each join's birth
    /// to the common sill of its children.
    fn check_tree<E>(&mut self, leaves: u64) -> Result<(), E> {
        let n = self.nodes.len();
        self.parents = reserve(n)?;
        for i in 0..n {
            self.meter.tick()?;
            let parent = self.nodes[i].parent.map(|p| self.index(p)).transpose()?;
            self.parents.push(parent);
        }
        let mut seen = filled(n, false)?;
        let mut slots = filled(self.children.len(), false)?;
        let mut leaf_count = 0_u64;
        for i in 0..n {
            self.meter.tick()?;
            if self.nodes[i].children.is_empty() {
                leaf_count += 1;
                continue;
            }
            let mut birth = None;
            let mut floor = i32::MAX;
            let mut last = None;
            for slot in self.nodes[i].children.clone() {
                self.meter.tick()?;
                let id = self.children[slot];
                if slots[slot] || last.is_some_and(|v| v >= id) {
                    return Err(TopologyError::Invalid("child order/overlap"));
                }
                slots[slot] = true;
                last = Some(id);
                let c = self.index(id)?;
                if seen[c] || self.parents[c] != Some(i) {
                    return Err(TopologyError::Invalid("child relation"));
                }
                seen[c] = true;
                let sill = self.sill(c, "missing child spill")?;
                if birth.is_some_and(|b| b != sill) {
                    return Err(TopologyError::Invalid("unequal child sills"));
                }
                birth = Some(sill);
                floor = floor.min(self.nodes[c].floor.raw());
            }
            if floor != self.nodes[i].floor.raw() {
                return Err(TopologyError::Invalid("internal floor"));
            }
            self.nodes[i].birth = birth.ok_or(TopologyError::Invalid("empty join"))?;
        }
        if leaf_count != leaves {
            return Err(TopologyError::Invalid("leaf count"));
        }
        for used in slots {
            self.meter.tick()?;
            if !used {
                return Err(TopologyError::Invalid("unowned child slot"));
            }
        }
        for i in 0..n {
            self.meter.tick()?;
            let spill = self.sill(i, "missing spill")?;
            let v = &self.nodes[i];
            if seen[i] != self.parents[i].is_some()
                || v.floor > v.birth
                || v.birth >= spill
                || self.parents[i].is_some_and(|p| self.nodes[p].birth != spill)
            {
                return Err(TopologyError::Invalid("retained capacity/parent"));
            }
            if let Some(AnnualDestination::Basin(id)) = v.destination {
                let target = self.index(id)?;
                if !self.nodes[target].children.is_empty() {
                    return Err(TopologyError::Invalid("nonleaf destination"));
                }
            }
        }
        Ok(())
    }
    /// The immutable leaf at an edge endpoint and the greatest component
    /// holding it below `sill`.
    fn component<E>(&mut self, at: CellIndex, sill: i32) -> Result<(BasinId, usize), E> {
        let leaf = BasinId(self.extent.anchor_key(at));
        let mut at = self.index(leaf)?;
        if !self.nodes[at].children.is_empty() {
            return Err(TopologyError::Invalid("nonleaf endpoint"));
        }
        loop {
            self.meter.tick()?;
            match self.parents[at] {
                Some(p) if self.nodes[p].birth.raw() < sill => at = p,
                _ => return Ok((leaf, at)),
            }
        }
    }
    /// Whether an edge at `sill` leaves this component at or above its own spill.
    fn is_root_at<E>(&self, at: usize, sill: i32) -> Result<bool, E> {
        Ok(self.parents[at].is_none() && self.sill(at, "root spill")?.raw() <= sill)
    }
    /// Replays the accepted edges: each joins two children of one retained
    /// parent at its birth, or connects roots of the exterior.
    fn replay<E>(
        &mut self,
        edges: impl IntoIterator<Item = std::result::Result<Saddle, E>>,
        leaves: u64,
    ) -> Result<Vec<AnnualJoin>, E> {
        let n = self.nodes.len();
        let mut union = reserve(n)?;
        union.extend(0..n);
        let mut counts = filled(n, 0_usize)?;
        let mut joins = reserve(usize::try_from(leaves).map_err(|_| TopologyError::Limit)?)?;
        let mut previous = None;
        let mut witness = 0_u64;
        let mut edges = edges.into_iter();
        loop {
            self.meter.tick()?;
            let Some(edge) = edges.next() else { break };
            let edge = edge.map_err(TopologyError::Input)?;
            if witness >= leaves || !edge.is_canonical(self.extent) {
                return Err(TopologyError::Invalid("edge count/codec"));
            }
            let key = edge_key(self.extent, edge);
            self.meter.tick()?;
            if previous.is_some_and(|v| v >= key) {
                return Err(TopologyError::Invalid("accepted edge order"));
            }
            previous = Some(key);
            let ordinal = witness;
            witness += 1;
            let sill = edge.sill_mm;
            let Node::Closed(left) = edge.left else {
                return Err(TopologyError::Invalid("exterior source"));
            };
            let (left_leaf, lc) = self.component(left, sill)?;
            let Node::Closed(right) = edge.right else {
                if !self.is_root_at(lc, sill)? {
                    return Err(TopologyError::Invalid("exterior edge below root spill"));
                }
                continue;
            };
            let (right_leaf, rc) = self.component(right, sill)?;
            if lc == rc {
                return Err(TopologyError::Invalid("edge internal below sill"));
            }
            if let Some(p) = self.parents[lc].filter(|p| self.parents[rc] == Some(*p)) {
                if self.nodes[p].birth.raw() != sill {
                    return Err(TopologyError::Invalid("join sill"));
                }
                let a = union_root(lc, &mut union, &mut self.meter)?;
                let b = union_root(rc, &mut union, &mut self.meter)?;
                if a == b {
                    return Err(TopologyError::Invalid("join cycle"));
                }
                union[b] = a;
                counts[p] += 1;
                joins.push(AnnualJoin {
                    parent: self.nodes[p].id,
                    left_child: self.nodes[lc].id,
                    right_child: self.nodes[rc].id,
                    left_leaf,
                    right_leaf,
                    witness: ordinal,
                });
            } else if !self.is_root_at(lc, sill)? || !self.is_root_at(rc, sill)? {
                return Err(TopologyError::Invalid(
                    "edge lacks retained join or exterior roots",
                ));
            }
        }
        if witness != leaves {
            return Err(TopologyError::Invalid("missing accepted edges"));
        }
        for (node, count) in self.nodes.iter().zip(counts) {
            self.meter.tick()?;
            if count != node.children.len().saturating_sub(1) {
                return Err(TopologyError::Invalid("incomplete join tree"));
            }
        }
        Ok(joins)
    }
}
