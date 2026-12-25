//! Signed annual flow on the actual receiver forest plus accepted witnessed MST.
use super::routing::{CellIndex, Extent, OutletKind, Receiver, RoutingStore, Tape};
use super::saddles::{edge_key, Node, Saddle};
use tektomancer_core::hydrology::{BasinId, Litres};
use tektomancer_core::GlobalCell;

mod pass;
mod stages;
use pass::Pass;

/// Reusable metric scratch, populated by the later global dry/wet-component pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlowMetrics {
    /// Original immutable-owner catchment count.
    pub catchment_cells: u32,
    /// Final directed upstream drainage count.
    pub drainage_cells: u32,
    /// Remaining incoming metric contributions.
    pub pending: u8,
    /// Maximum incoming stream order seen so far.
    pub max_in_order: u8,
    /// Number of incoming contributions sharing that maximum.
    pub max_in_ties: u8,
    /// Final directed stream order.
    pub order: u8,
    /// Chosen downstream channel distance; MAX with no chosen target.
    pub hand_distance_mm: u64,
    /// Chosen actual downstream reference cell.
    pub hand_at: Option<CellIndex>,
    /// Initially dry local R; later the documented scalar annual flow summary.
    pub scalar_annual: u64,
}
impl Default for FlowMetrics {
    fn default() -> Self {
        Self {
            catchment_cells: 0,
            drainage_cells: 0,
            pending: 0,
            max_in_order: 0,
            max_in_ties: 0,
            order: 0,
            hand_distance_mm: u64::MAX,
            hand_at: None,
            scalar_annual: 0,
        }
    }
}
/// One fixed logical fine-flow scratch row; disk encoding is explicit and private.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FlowRecord {
    /// Signed source initially, then the complete rooted subtree sum.
    pub net: i128,
    /// Actual neighboring BFS parent; absent before visitation or at an exterior seed.
    pub parent: Option<CellIndex>,
    /// Whether BFS has assigned this cell to the rooted fine tree.
    pub visited: bool,
    /// Accepted-saddle D8 adjacency, using routing's DIRECTIONS order; symmetric on land.
    pub selected: u8,
    /// Accepted saddle with an actual absent outside endpoint.
    pub exterior: bool,
    /// Actual positive-depth representative lake, absent on dry land and ocean.
    pub lake: Option<BasinId>,
    /// Shared representative surface; canonical zero when lake is absent.
    pub surface_mm: i32,
    /// Later metrics share this same private fixed-record store.
    pub metrics: FlowMetrics,
}
/// Indexed fixed rows; the concrete disk adapter and tiny memory fixture share this contract.
pub trait FlowStore {
    /// Backend failure; any failure abandons the private output transaction.
    type Error;
    /// The same exact rectangle as the immutable routing store.
    fn extent(&self) -> Extent;
    /// Read a coherent initialized row.
    /// # Errors
    /// Returns checked index, corruption, resource or I/O failures from the backend.
    fn read(&mut self, at: CellIndex) -> std::result::Result<FlowRecord, Self::Error>;
    /// Write a coherent row, preserving dirty data if eviction fails.
    /// # Errors
    /// Returns checked index, record, resource or I/O failures from the backend.
    fn write(&mut self, at: CellIndex, row: FlowRecord) -> std::result::Result<(), Self::Error>;
}
/// One canonical source row per modeled ordinal, including zero-valued marine rows.
#[derive(Debug, Clone, Copy)]
pub struct CellSource {
    /// Strictly consecutive source ordinal; prevents repeated terminal debits.
    pub at: CellIndex,
    /// Annual physical precipitation P.
    pub precipitation: Litres,
    /// Annual effective land loss A, with 0<=A<=P.
    pub land_loss: Litres,
    /// Annual open-water evaporation E.
    pub evaporation: Litres,
    /// One-time unsupported band's explicit adjustment, only at a closed terminal.
    pub marginal: Litres,
    /// Actual positive-depth lake identity and surface.
    pub wet: Option<(BasinId, i32)>,
}
/// Actual physical endpoint of a directed nonzero annual edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowTarget {
    /// Another nonmarine cell.
    Cell(GlobalCell),
    /// Actual neighboring connected marine cell; sea surface is zero.
    Sea(GlobalCell),
    /// Outside the rectangle at the actual source rim cell.
    DomainExport,
}
/// Streamed visible edge or true exterior export; internal same-lake edges are omitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirectedFlow {
    /// Actual upstream cell after signed flow orientation.
    pub from: GlobalCell,
    /// Actual target, without a synthetic boundary coordinate.
    pub to: FlowTarget,
    /// Strictly positive annual whole litres on this edge.
    pub annual: Litres,
}
/// Caller-owned logical work and aggregate-source admission; storage has separate byte/I/O caps.
#[derive(Debug, Clone, Copy)]
pub struct FlowLimits {
    /// Attempted routing/flow/tape operations, source/edge reads and neighbor visits.
    pub operations: u64,
    /// Maximum sum of absolute initialized cell sources, at most 2^80 litres.
    pub absolute_litres: u128,
    /// Exact accepted MST edge count, equal to the closed terminal count.
    pub accepted_edges: u64,
}
/// Counted work and exact external net after all internal transfers cancel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FlowWork {
    /// Attempted logical work.
    pub operations: u64,
    /// Nonmarine cells visited and accumulated exactly once.
    pub cells: u64,
    /// Sum of nonnegative real exterior exports.
    pub exterior_litres: u128,
}
/// Failure publishes no final geometry; callbacks write only into the private transaction.
#[derive(Debug, thiserror::Error)]
pub enum FlowError<R, F, E> {
    /// Immutable terrain/routing or reusable tape operation failed.
    #[error("fine-flow routing failed")]
    Routing(#[source] R),
    /// Fixed scratch operation failed.
    #[error("fine-flow scratch failed")]
    Store(#[source] F),
    /// Input source/edge or output callback failed.
    #[error("fine-flow stream failed")]
    Stream(#[source] E),
    /// Invalid physical tree, source, geometry or supported direction.
    #[error("invalid fine flow: {0}")]
    Invalid(&'static str),
    /// Numeric, source, or work admission failed.
    #[error("fine-flow resource limit")]
    Limit,
}
type Result<T, R, F, E> = std::result::Result<T, FlowError<R, F, E>>;
/// Solve the real fine tree; neither coarse injection nor a second overflow source is added.
///
/// Routing and wet membership have already been globally solved. Source/edge
/// inputs and output share E; the caller maps concrete stream failures into its
/// orchestration error. Output is private until the full function succeeds.
/// Original receiver records remain unchanged; only their reusable Frontier tape
/// is cleared and reused. Callers must finish any prior tape consumer first.
///
/// Each canonical source is requested with a short borrow of the existing
/// routing store: the callback may read routing while constructing its one
/// source row. Exactly N callbacks occur on successful input.
///
/// # Errors
/// Rejects missing/duplicate sources, invalid saddles, disconnected/cyclic fine
/// trees, repeated or nonterminal marginal debits, each exterior import,
/// unsupported visible flow, storage/stream failures and exhausted reservations.
pub fn run_with_source<R: RoutingStore, F: FlowStore, E>(
    routing: &mut R,
    store: &mut F,
    mut get_source: impl FnMut(&mut R, CellIndex) -> std::result::Result<CellSource, E>,
    saddles: impl IntoIterator<Item = std::result::Result<Saddle, E>>,
    limits: FlowLimits,
    output: impl FnMut(DirectedFlow) -> std::result::Result<(), E>,
) -> Result<FlowWork, R::Error, F::Error, E> {
    run_sources(
        routing,
        store,
        |routing, at| at.map(|at| get_source(routing, at)).transpose(),
        saddles,
        limits,
        output,
    )
}
fn run_sources<R: RoutingStore, F: FlowStore, E>(
    routing: &mut R,
    store: &mut F,
    get_source: impl FnMut(&mut R, Option<CellIndex>) -> std::result::Result<Option<CellSource>, E>,
    saddles: impl IntoIterator<Item = std::result::Result<Saddle, E>>,
    limits: FlowLimits,
    output: impl FnMut(DirectedFlow) -> std::result::Result<(), E>,
) -> Result<FlowWork, R::Error, F::Error, E> {
    let extent = routing.extent();
    if extent != store.extent() || limits.absolute_litres > 1_u128 << 80 {
        return Err(FlowError::Limit);
    }
    let mut p = Pass {
        routing,
        store,
        extent,
        limits,
        work: FlowWork::default(),
        marker: std::marker::PhantomData,
    };
    let total = p.initialize(get_source)?;
    p.select(saddles)?;
    let cells = p.root()?;
    p.accumulate(cells, output)?;
    if i128::try_from(p.work.exterior_litres).map_err(|_| FlowError::Limit)? != total {
        return Err(FlowError::Invalid("fine-tree conservation"));
    }
    Ok(p.work)
}
