//! Small worlds and the stages of `shared_solve` chained over them (logic/02
//! steps 3 to 6). A test runs the chain as it is, or up to one stage, changes
//! what that stage reads, and sees why it is refused.
// The worlds are small and their numbers fit any type.
#![allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
#![allow(clippy::cast_sign_loss)]
use super::annual::{self, AnnualBand, AnnualInput, AnnualJoin, AnnualLimits, AnnualNode};
use super::annual_aggregation as summing;
use super::annual_aggregation::{cell_budget_with, AnnualCell, DirectSource, Terminal};
use super::annual_records::{lake_records, reconcile_balance, RecordLimits};
use super::annual_topology::{self, TopologyLimits};
use super::annual_transfers::{self as transfers, LeafFlow, TransferLimits, TreeTransfer};
use super::extraction::{self, ExtractionBudget, OwnedChannelCell};
use super::fine_flow::{self, CellSource, DirectedFlow, FlowLimits, FlowRecord, FlowTarget};
use super::flow_metrics::{self, MetricsLimits};
use super::hierarchy::{self, BoundSpill, Minimum};
use super::hierarchy_disk::{DiskError, DiskHierarchyStore, DiskLimits};
use super::mst::{self, MstLimits, ReadLimits};
use super::routing::{self, CellIndex, CellRecord, Extent, OutletKind, Receiver, RoutingStore};
use super::witness_binding::{BreakpointRegistry, WitnessResolver};
use super::{ocean, physics::SolvePhysics, routing::Tape, saddles::Saddle};
use crate::orchestrator::child_links::{ChildLimits, DiskChildLinks, CHILD_FILE};
use crate::temp::Temp;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tektomancer_core::formats::hydrology::{encode_record, BasinNodeRow, FixedRecord};
use tektomancer_core::hydrology::{AnnualWaterBalance, BasinId, ChannelEdge, Litres};
use tektomancer_core::hydrology::{GlobalLake, GlobalReach};
use tektomancer_core::{GlobalCell, HeightMm, RainfallMm};

/// The changes that make a valid input wrong, under the reason each is refused
/// for: `input: Type => "reason": change, change; "reason": change;`.
macro_rules! changes {
    ($input:ident: $kind:ty => $($why:literal: $($change:expr),+;)+) => {
        &[$($((
            $why,
            stringify!($change),
            (|$input: &mut $kind| { $change; }) as fn(&mut $kind),
        )),+),+]
    };
}

/// A struct of limits, ample but for those after the semicolon.
macro_rules! ample {
    ($kind:ty: $($field:ident)+ $(; $($set:ident $value:expr),+)?) => {{
        type Limits = $kind;
        Limits { $($field: AMPLE.into(),)+ $($($set: $value,)+)? }
    }};
}

mod areas;
mod basins;
mod ceilings;
mod codecs;
mod forcing;
mod prepared;
mod stored;
mod water;
mod worlds;

/// The reason a change is refused for, its text and what it does.
type Change<T> = (&'static str, &'static str, fn(&mut T));
type Failure = Box<dyn std::error::Error>;
type Outcome<T = ()> = Result<T, Failure>;
/// What ultimately went wrong.
fn cause(e: &dyn std::error::Error) -> String {
    e.source().map_or_else(|| e.to_string(), cause)
}
/// Why a run failed, or nothing.
fn refusal<T, E: Into<Failure>>(run: Result<T, E>) -> String {
    run.map_or_else(|e| cause(&*e.into()), |_| String::new())
}
/// Checks that `valid` runs, and that each change to it is refused as listed, or
/// runs too where the reason is empty.
fn refuses<T: Clone, V, E: Into<Failure>>(
    valid: &T,
    mut run: impl FnMut(&mut T) -> Result<V, E>,
    changes: &[Change<T>],
) {
    assert_eq!(refusal(run(&mut valid.clone())), "");
    for (why, what, change) in changes {
        let mut input = valid.clone();
        change(&mut input);
        let got = refusal(run(&mut input));
        let fits = got.ends_with(why) && got.is_empty() == why.is_empty();
        assert!(fits, "{what}: {got:?}, not {why:?}");
    }
}
fn all<T, E: Into<Failure>>(rows: impl IntoIterator<Item = Result<T, E>>) -> Outcome<Vec<T>> {
    rows.into_iter().map(|r| r.map_err(Into::into)).collect()
}
fn encoded<T: FixedRecord>(rows: &[T]) -> Vec<u8> {
    let rows = rows.iter().map(|r| encode_record(r).unwrap());
    rows.flatten().collect()
}
/// A cell by its number, whatever the domain.
fn cell(raw: u32) -> CellIndex {
    CellIndex::new(raw, Extent::new(40_000, 40_000).unwrap()).unwrap()
}
fn place(x: u32, y: u32) -> GlobalCell {
    GlobalCell { x, y }
}

/// The failure a store in memory reports once its fuse is burnt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("cut")]
pub struct Cut;
fn burn(fuse: &mut u64) -> Result<(), Cut> {
    *fuse = fuse.checked_sub(1).ok_or(Cut)?;
    Ok(())
}

/// Routing records and tapes in memory; `fuse` calls succeed before one fails.
#[derive(Clone)]
pub struct MemoryPages {
    extent: Extent,
    records: Vec<CellRecord>,
    tapes: [Vec<CellIndex>; 2],
    fuse: u64,
}
impl MemoryPages {
    /// Fresh records of a whole domain.
    pub fn new(extent: Extent, heights: &[i32], marine: &[bool]) -> Self {
        let cells = heights.iter().zip(marine);
        Self {
            extent,
            records: cells.map(|(&h, &m)| CellRecord::prepared(h, m)).collect(),
            tapes: Default::default(),
            fuse: u64::MAX,
        }
    }
    /// Changes the bytes of one record: height, flat rank, owner (4 each),
    /// receiver and flags.
    fn edit(&mut self, at: u32, change: impl FnOnce(&mut [u8; 16])) {
        let record = &mut self.records[at as usize];
        let mut row = record.encode();
        change(&mut row);
        *record = CellRecord::decode(row, self.extent, cell(at)).unwrap();
    }
}
impl RoutingStore for MemoryPages {
    type Error = Cut;
    fn extent(&self) -> Extent {
        self.extent
    }
    fn read(&mut self, at: CellIndex) -> Result<CellRecord, Cut> {
        burn(&mut self.fuse)?;
        Ok(self.records[at.raw() as usize])
    }
    fn write(&mut self, at: CellIndex, record: CellRecord) -> Result<(), Cut> {
        self.records[at.raw() as usize] = record;
        burn(&mut self.fuse)
    }
    fn mark_marine(&mut self, at: CellIndex) -> Result<(), Cut> {
        let height = self.records[at.raw() as usize].height();
        self.write(at, CellRecord::prepared(height, true))
    }
    fn clear(&mut self, tape: Tape) -> Result<(), Cut> {
        self.tapes[tape.slot()].clear();
        burn(&mut self.fuse)
    }
    fn len(&self, tape: Tape) -> u32 {
        self.tapes[tape.slot()].len() as u32
    }
    fn push(&mut self, tape: Tape, at: CellIndex) -> Result<(), Cut> {
        self.tapes[tape.slot()].push(at);
        burn(&mut self.fuse)
    }
    fn get(&mut self, tape: Tape, position: u32) -> Result<CellIndex, Cut> {
        burn(&mut self.fuse)?;
        Ok(self.tapes[tape.slot()][position as usize])
    }
}

/// Fine-flow rows in memory, with the same fuse.
#[derive(Clone)]
struct Flows {
    extent: Extent,
    rows: Vec<FlowRecord>,
    fuse: u64,
}
impl fine_flow::FlowStore for Flows {
    type Error = Cut;
    fn extent(&self) -> Extent {
        self.extent
    }
    fn read(&mut self, at: CellIndex) -> Result<FlowRecord, Cut> {
        burn(&mut self.fuse)?;
        Ok(self.rows[at.raw() as usize])
    }
    fn write(&mut self, at: CellIndex, row: FlowRecord) -> Result<(), Cut> {
        self.rows[at.raw() as usize] = row;
        burn(&mut self.fuse)
    }
}

/// A scratch directory whose path always has 160 bytes, so that reservations
/// charging the path are the same numbers everywhere.
fn room() -> (PathBuf, Temp) {
    let temp = Temp::new();
    let path = temp.join("x".repeat(159 - temp.as_os_str().len()));
    std::fs::create_dir(&path).unwrap();
    (path, temp)
}

/// Large enough for any world here, small enough to add up.
const AMPLE: u64 = 1 << 40;

/// Declares the ceilings the stages run under with ample ones.
macro_rules! caps {
    ($($name:ident: $kind:ty = $ample:expr;)+) => {
        #[derive(Clone, Copy)]
        struct Caps { $($name: $kind,)+ }
        impl Caps {
            fn ample() -> Self { Self { $($name: $ample,)+ } }
        }
    };
}
caps! {
    ocean: ocean::Limits = ample! { ocean::Limits: reads marks tape_operations };
    routing: routing::Limits =
        ample! { routing::Limits: cell_reads cell_writes tape_reads tape_writes };
    mst: MstLimits = ample! { MstLimits: max_leaves ram_bytes scratch_bytes io_bytes
        io_operations slot_reads slot_writes comparisons routing_reads scan_candidates;
        cache_pages 1, sort_buffer_records 2 };
    replay: ReadLimits = ample! { ReadLimits: ram_bytes io_bytes io_operations comparisons };
    // The path and one resident page.
    disk: DiskLimits =
        ample! { DiskLimits: scratch_bytes io_bytes io_operations; cache_bytes 18_240 };
    basins: hierarchy::Limits = ample! { hierarchy::Limits: leaves store_operations };
    breakpoints: u64 = 1 << 20;
    breakpoint_ram: u64 = AMPLE;
    binding_reads: u64 = AMPLE;
    topology: TopologyLimits = ample! { TopologyLimits: nodes leaves ram_bytes operations };
    sums: summing::AggregationLimits =
        ample! { summing::AggregationLimits: ram_bytes bands operations };
    annual: AnnualLimits = ample! { AnnualLimits: ram_bytes nodes bands events };
    transfers: TransferLimits = ample! { TransferLimits: leaves ram_bytes };
    records: RecordLimits = ample! { RecordLimits: ram_bytes source_reads };
    flow: FlowLimits =
        ample! { FlowLimits: operations accepted_edges; absolute_litres 1 << 80 };
    metrics: MetricsLimits = ample! { MetricsLimits: ram_bytes lakes lake_edges operations };
    extraction: u64 = AMPLE;
}

/// Bed heights in millimetres with the rain in millimetres a year and the
/// open-water evaporation in micrometres a month of every cell.
#[derive(Clone)]
struct World {
    extent: Extent,
    bed: Vec<i32>,
    rain: Vec<u16>,
    evaporation: Vec<u32>,
    physics: SolvePhysics,
}
impl World {
    /// A sea `width` cells wide under one climate and the rules of recipe 8.
    fn sea(width: u32, height: u32, rain: u16, evaporation: u32) -> Self {
        let extent = Extent::new(width, height).unwrap();
        let cells = extent.cells() as usize;
        Self {
            extent,
            bed: vec![-1; cells],
            rain: vec![rain; cells],
            evaporation: vec![evaporation; cells],
            physics: SolvePhysics::default(),
        }
    }
    /// A map of whitespace-separated heights.
    fn draw(map: &str, rain: u16, evaporation: u32) -> Self {
        let bed = map.split_whitespace().map(|h| h.parse().unwrap());
        let (bed, height) = (bed.collect::<Vec<i32>>(), map.trim().lines().count());
        let (width, height) = ((bed.len() / height) as u32, height as u32);
        let sea = Self::sea(width, height, rain, evaporation);
        Self { bed, ..sea }
    }
    /// The chain as the named stage finds it.
    fn before(&self, stage: &str) -> Chain {
        let mut chain = Chain::new(self, Caps::ample());
        for (_, run) in STAGES.iter().take_while(|(name, _)| *name != stage) {
            run(&mut chain).unwrap();
        }
        chain
    }
    fn solve(&self) -> Chain {
        self.before("")
    }
}

/// Three pits in one bowl, joined at 5 and at 10, whose rim lets the water out
/// to the sea in the east at 12.
const PITS: &str = "
    20 20 20 20 20 20 20  0
    20 11 11 11 11 11 20  0
    20  1  5  2 10  3 12  0
    20 11 11 11 11 11 20  0
    20 20 20 20 20 20 20  0";

/// What the stages hand on. Every field a stage reads can be changed before it.
#[derive(Clone)]
struct Chain {
    world: World,
    caps: Caps,
    routing: MemoryPages,
    flow: Flows,
    /// How the answers of the spill resolver are bent.
    bend: fn(&mut BoundSpill),
    registry: Option<Arc<BreakpointRegistry>>,
    annual: annual::AnnualSolution,
    minima: Vec<Minimum>,
    edges: Vec<Saddle>,
    basins: Vec<BasinNodeRow>,
    /// The elder table as it is stored.
    elders: Vec<u8>,
    children: Vec<BasinId>,
    joins: Vec<AnnualJoin>,
    nodes: Vec<AnnualNode>,
    cells: Vec<AnnualCell>,
    bands: Vec<AnnualBand>,
    /// Land that drains to the sea, and out of the domain.
    direct: [DirectSource; 2],
    nets: Vec<LeafFlow>,
    moved: Vec<TreeTransfer>,
    lakes: Vec<GlobalLake>,
    sources: Vec<CellSource>,
    edges_out: Vec<DirectedFlow>,
    /// What the fine flow brings to the sea, and out of the domain.
    out: [Litres; 2],
    balance: AnnualWaterBalance,
    reaches: Vec<GlobalReach>,
    channels: Vec<ChannelEdge>,
    owned: Vec<OwnedChannelCell>,
}
type Stage = fn(&mut Chain) -> Outcome;
const STAGES: [(&str, Stage); 13] = [
    ("sea", Chain::flood),
    ("routes", Chain::route),
    ("saddles", Chain::accept),
    ("basins", Chain::nest),
    ("topology", Chain::adapt),
    ("bands", Chain::sum),
    ("nets", Chain::fill),
    ("transfers", Chain::normalize),
    ("lakes", Chain::record),
    ("flow", Chain::pass),
    ("balance", Chain::close),
    ("metrics", Chain::measure),
    ("reaches", Chain::save),
];

impl Chain {
    fn new(world: &World, caps: Caps) -> Self {
        let (extent, cells) = (world.extent, world.bed.len());
        Self {
            routing: MemoryPages::new(extent, &world.bed, &vec![false; cells]),
            flow: Flows {
                extent,
                rows: vec![FlowRecord::default(); cells],
                fuse: u64::MAX,
            },
            world: world.clone(),
            caps,
            bend: |_| {},
            registry: None,
            annual: annual::AnnualSolution {
                lakes: vec![],
                leaf_net: vec![],
                balance: AnnualWaterBalance::default(),
                events: 0,
            },
            minima: vec![],
            edges: vec![],
            basins: vec![],
            elders: vec![],
            children: vec![],
            joins: vec![],
            nodes: vec![],
            cells: vec![],
            bands: vec![],
            direct: Default::default(),
            nets: vec![],
            moved: vec![],
            lakes: vec![],
            sources: vec![],
            edges_out: vec![],
            out: Default::default(),
            balance: AnnualWaterBalance::default(),
            reaches: vec![],
            channels: vec![],
            owned: vec![],
        }
    }
    fn flood(&mut self) -> Outcome {
        ocean::connect(&mut self.routing, self.caps.ocean)?;
        Ok(())
    }
    fn route(&mut self) -> Outcome {
        let hashed = self.world.physics.hashed_flat_ties;
        routing::route_and_own_with(&mut self.routing, self.caps.routing, hashed)?;
        Ok(())
    }
    fn accept(&mut self) -> Outcome {
        let (dir, _temp) = room();
        let product = mst::produce(&mut self.routing, &dir, self.caps.mst)?;
        self.edges = all(product.edges.replay(self.caps.replay)?)?;
        self.minima = all(product.minima)?;
        Ok(())
    }
    fn nest(&mut self) -> Outcome {
        let ((dir, _temp), caps, extent) = (room(), self.caps, self.world.extent);
        let mut store = basin_store(&dir, extent, caps.disk)?;
        let mut registry = BreakpointRegistry::new::<Cut>(caps.breakpoints, caps.breakpoint_ram)?;
        let (routing, bend) = (&mut self.routing, self.bend);
        let mut resolver = WitnessResolver::new(routing, &mut registry, caps.binding_reads);
        let mut lost = Ok(());
        let bind = |w| {
            let mut bound = resolver.resolve(w).map_err(|e| {
                lost = Err(e);
                DiskError::Invalid("lost")
            })?;
            bend(&mut bound);
            Ok(bound)
        };
        let (minima, edges) = (self.minima.iter(), self.edges.iter());
        let (n, minima) = (minima.len() as u64, minima.copied().map(Ok));
        let (edges, caps) = (edges.copied().map(Ok), caps.basins);
        let built = hierarchy::build(extent, n, minima, edges, &mut store, caps, bind);
        lost?;
        built?;
        store.finish()?;
        let (nodes, leaves) = store.output_counts()?;
        self.basins = all((0..nodes).map(|i| store.output_node(i)))?;
        self.elders = std::fs::read(store.output_paths()?.1)?;
        let ids = std::fs::read(dir.join(CHILD_FILE))?;
        let ids = ids.as_chunks().0.iter().copied();
        self.children = ids.map(|id| BasinId(u64::from_le_bytes(id))).collect();
        self.registry = Some(Arc::new(registry));
        self.caps.topology.nodes = nodes;
        self.caps.topology.leaves = leaves;
        self.caps.flow.accepted_edges = leaves;
        Ok(())
    }
    fn adapt(&mut self) -> Outcome {
        let (extent, caps) = (self.world.extent, self.caps.topology);
        let rows = self.basins.iter().cloned().map(Ok::<_, Cut>);
        let edges = self.edges.iter().copied().map(Ok);
        let (ids, registry) = (&self.children, self.registry.as_ref().unwrap());
        let built = annual_topology::adapt(extent, rows, ids, edges, registry, caps)?;
        (self.nodes, self.joins) = (built.nodes, built.joins);
        self.cells = extent.indices().map(|at| self.cell(at)).collect();
        Ok(())
    }
    /// A cell under its rain, with the terminal its owner drains to.
    fn cell(&self, at: CellIndex) -> AnnualCell {
        let (world, i) = (&self.world, at.raw() as usize);
        let owner = self.routing.records[i].owner().unwrap();
        let end = self.routing.records[owner.raw() as usize];
        let terminal = match end.receiver(world.extent, owner) {
            Some(Receiver::Stop(OutletKind::MarineEntry)) if owner == at => Terminal::Marine,
            Some(Receiver::Stop(OutletKind::MarineEntry)) => Terminal::Sea,
            Some(Receiver::Stop(OutletKind::DomainExport)) => Terminal::DomainExport,
            _ => Terminal::Basin(BasinId(world.extent.anchor_key(owner))),
        };
        let (rain, evaporation) = match terminal {
            Terminal::Marine => (0, 0),
            _ => (world.rain[i], world.evaporation[i]),
        };
        AnnualCell {
            at: world.extent.cell(at),
            bed: HeightMm::new(world.bed[i]),
            rain: RainfallMm::new(rain),
            evaporation_um: [evaporation; 12],
            terminal,
        }
    }
    fn sum(&mut self) -> Outcome {
        let nodes = std::mem::take(&mut self.nodes);
        let sums = summing::Aggregator::new(self.world.extent, nodes, self.caps.sums)?;
        let mut sums = sums.with_runoff(self.world.physics.runoff);
        self.cells.iter().try_for_each(|cell| sums.push(cell))?;
        let sums = sums.finish()?;
        (self.nodes, self.bands) = (sums.nodes, sums.bands);
        self.direct = [sums.sea, sums.domain];
        Ok(())
    }
    fn fill(&mut self) -> Outcome {
        let input = AnnualInput {
            nodes: &self.nodes,
            children: &self.children,
            bands: &self.bands,
            joins: &self.joins,
        };
        self.annual = annual::solve_annual(input, self.caps.annual)?;
        for l in &self.annual.leaf_net {
            self.nets.push(LeafFlow {
                leaf: l.leaf,
                net_litres: l.net_litres,
                lake: l.lake,
                surface: l.surface,
            });
        }
        let cells = self.world.extent.indices();
        self.sources = cells.map(|at| self.source(at)).collect();
        Ok(())
    }
    /// A cell's water as the fine flow takes it.
    fn source(&self, at: CellIndex) -> CellSource {
        let (cell, id) = (self.cell(at), self.world.extent.anchor_key(at));
        let runoff = self.world.physics.runoff;
        let budget = cell_budget_with(runoff, cell.rain, &cell.evaporation_um);
        let mut leaves = self.annual.leaf_net.iter();
        let leaf = leaves.find(|l| cell.terminal == Terminal::Basin(l.leaf));
        let ends = leaf.filter(|l| l.leaf.0 == id);
        let lake = leaf.and_then(|l| Some((l.lake?, l.surface?.raw())));
        CellSource {
            at,
            precipitation: budget.precipitation,
            land_loss: budget.land_loss,
            evaporation: budget.evaporation,
            marginal: ends.map_or(Litres(0), |l| l.marginal_cost),
            wet: lake.filter(|&(_, surface)| cell.bed.raw() < surface),
        }
    }
    fn normalize(&mut self) -> Outcome {
        let (extent, caps) = (self.world.extent, self.caps.transfers);
        let made = transfers::normalize_transfers(extent, &self.nets, &self.edges, caps)?;
        self.moved = made.transfers;
        Ok(())
    }
    fn record(&mut self) -> Outcome {
        let (nodes, moved) = (&self.nodes, &self.moved);
        let (routing, caps) = (&mut self.routing, self.caps.records);
        self.lakes = lake_records(routing, nodes, &self.annual, moved, caps)?;
        Ok(())
    }
    fn pass(&mut self) -> Outcome {
        let (sources, mut out) = (&self.sources, Vec::new());
        let source = |_: &mut _, at: CellIndex| Ok::<_, Cut>(sources[at.raw() as usize]);
        let (routing, flow, caps) = (&mut self.routing, &mut self.flow, self.caps.flow);
        let edges = self.edges.iter().copied().map(Ok);
        let keep = |e| {
            out.push(e);
            Ok(())
        };
        let work = fine_flow::run_with_source(routing, flow, source, edges, caps, keep)?;
        let mut left = [Litres(0); 2];
        for e in &out {
            match e.to {
                FlowTarget::Sea(_) => left[0].0 += e.annual.0,
                FlowTarget::DomainExport => left[1].0 += e.annual.0,
                FlowTarget::Cell(_) => {}
            }
        }
        assert_eq!(work.exterior_litres, left[0].0 + left[1].0);
        (self.edges_out, self.out) = (out, left);
        Ok(())
    }
    fn close(&mut self) -> Outcome {
        let ([sea, outside], [to_sea, to_outside]) = (self.direct, self.out);
        let closed = self.annual.balance;
        self.balance = reconcile_balance::<Cut>(closed, sea, outside, to_sea, to_outside)?;
        Ok(())
    }
    fn measure(&mut self) -> Outcome {
        let to_water = self.world.physics.hand_to_standing_water;
        let (routing, flow, lakes) = (&mut self.routing, &mut self.flow, &self.lakes);
        flow_metrics::run_with(routing, flow, lakes, self.caps.metrics, to_water)?;
        Ok(())
    }
    fn save(&mut self) -> Outcome {
        let remaining = self.caps.extraction;
        let mut budget = ExtractionBudget { remaining };
        for at in self.world.extent.indices() {
            let (routing, flow) = (&mut self.routing, &mut self.flow);
            let saved = extraction::cell(routing, flow, at, &mut budget)?;
            self.reaches.extend(saved.reaches.into_iter().flatten());
            self.channels.extend(saved.channels.into_iter().flatten());
            self.owned.extend(saved.owned);
        }
        Ok(())
    }
}

/// A basin store that has claimed `dir` but written nothing.
fn basin_store(dir: &Path, extent: Extent, disk: DiskLimits) -> Outcome<DiskHierarchyStore> {
    let mut child = ChildLimits::required(dir, 2, 2 * u64::from(extent.cells()))?;
    child.io_bytes = u128::MAX;
    (child.io_operations, child.comparisons) = (u64::MAX, u64::MAX);
    let links = DiskChildLinks::create(dir, child)?;
    Ok(DiskHierarchyStore::new(dir, extent, disk, links)?)
}
