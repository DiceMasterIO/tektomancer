//! Bounded saved-feature tables and area lookup after the physical solve completes.
#![deny(missing_docs)]

use super::annual::{AnnualNode, LeafNet};
use super::extraction::{self, ExtractError, ExtractionBudget};
use super::fine_flow::{FlowRecord, FlowStore};
use super::routing::{CellIndex, Extent, OutletKind, Receiver, RoutingStore, DIRECTIONS};
use std::collections::{BTreeMap, BTreeSet};
use tektomancer_core::hydrology::{
    self, AnnualCatchment, BasinId, CatchmentId, CrossingId, GlobalReach, HydrologyDomain, ReachId,
    ReceivingAccount, SharedCrossing, CHANNEL_DISCHARGE,
};
use tektomancer_core::AreaCoord;

/// Explicit feature-index reservation; no full fine-cell array is allocated here.
#[derive(Debug, Clone, Copy)]
pub struct IndexLimits {
    /// Own maps, final vectors and spatial-reference overlap in bytes.
    pub ram_bytes: u64,
    /// Maximum sum of actual reach, crossing and catchment rows.
    pub records: u64,
    /// Maximum copied area-to-reach references, including physical width halo.
    pub area_references: u64,
    /// Source reads, extraction work, retained rows and spatial candidate visits.
    pub operations: u64,
}

/// Completed immutable tables, with canonical row ordering for fixed-record writers.
pub struct FinalIndex {
    /// Exact modeled and exported rectangle.
    pub domain: HydrologyDomain,
    /// Sorted unique actual saved edges and explicit terminal points.
    pub reaches: Vec<GlobalReach>,
    /// Sorted unique real boundary adjacencies.
    pub crossings: Vec<SharedCrossing>,
    /// Sorted nonempty original contributing owners, including direct marine terminals.
    pub catchments: Vec<AnnualCatchment>,
    /// Row-major exported area lists: width seeds plus one-hop incident endpoint rows.
    /// Each list is sorted/unique; added incident rows are not recursively expanded.
    pub area_reaches: Vec<Vec<usize>>,
    /// Counted work used by the completed construction.
    pub operations: u64,
    /// Conservative admitted peak owned payload for the actual record counts.
    pub payload_bytes: u64,
}

/// Original backend failures, invalid completed state or exceeded explicit admission.
#[derive(Debug, thiserror::Error)]
pub enum IndexError<R, F> {
    /// Physical terrain/owner read failed.
    #[error("final feature-index terrain read failed")]
    Routing(#[source] R),
    /// Completed metrics read failed.
    #[error("final feature-index flow read failed")]
    Flow(#[source] F),
    /// Physical saved-edge extraction failed.
    #[error("final feature-index extraction failed")]
    Extract(#[source] ExtractError<R, F>),
    /// The supplied completed authorities disagree.
    #[error("invalid final feature index: {0}")]
    Invalid(&'static str),
    /// Checked count, allocation, RAM or work admission failed.
    #[error("final feature-index resource limit")]
    Limit,
}

/// Conservative owned payload, including map-to-vector and area-vector growth overlap.
#[must_use]
pub fn required_ram(records: u64, references: u64, areas: u64) -> Option<u64> {
    records
        .checked_mul(512)?
        .checked_add(references.checked_mul(96)?)?
        .checked_add(areas.checked_mul(4096)?)?
        .checked_add(65536)
}

/// Rows and references admitted so far, with the remaining counted work.
struct Admission {
    limits: IndexLimits,
    work: ExtractionBudget,
    areas: u64,
    records: u64,
    references: u64,
}
impl Admission {
    fn charge<R, F>(&mut self, n: u64) -> Result<(), IndexError<R, F>> {
        self.work.remaining = self
            .work
            .remaining
            .checked_sub(n)
            .ok_or(IndexError::Limit)?;
        Ok(())
    }
    /// Owned payload of the current counts, refused above any ceiling.
    fn payload<R, F>(&self) -> Result<u64, IndexError<R, F>> {
        required_ram(self.records, self.references, self.areas)
            .filter(|&bytes| {
                self.records <= self.limits.records
                    && self.references <= self.limits.area_references
                    && bytes <= self.limits.ram_bytes
            })
            .ok_or(IndexError::Limit)
    }
    /// Admits one saved row, then inserts it under its unique identity.
    fn insert<K: Ord, V, R, F>(
        &mut self,
        rows: &mut BTreeMap<K, V>,
        key: K,
        row: V,
        duplicate: &'static str,
    ) -> Result<(), IndexError<R, F>> {
        self.records = self.records.checked_add(1).ok_or(IndexError::Limit)?;
        self.payload()?;
        self.charge(1)?;
        if rows.insert(key, row).is_some() {
            return Err(IndexError::Invalid(duplicate));
        }
        Ok(())
    }
    fn reference<R, F>(&mut self) -> Result<(), IndexError<R, F>> {
        self.references = self.references.checked_add(1).ok_or(IndexError::Limit)?;
        self.payload().map(drop)
    }
}
fn count<R, F>(n: usize) -> Result<u64, IndexError<R, F>> {
    u64::try_from(n).map_err(|_| IndexError::Limit)
}
fn collect<K, V, R, F>(map: BTreeMap<K, V>) -> Result<Vec<V>, IndexError<R, F>> {
    let mut rows = Vec::new();
    rows.try_reserve_exact(map.len())
        .map_err(|_| IndexError::Limit)?;
    rows.extend(map.into_values());
    Ok(rows)
}

/// Index only saved water features after fine-flow and metric success.
/// Borrowed terrain, flow pages, hierarchy nodes and leaf state have separate reservations.
/// Ordered-map lookup cost is bounded by log(record cap); library comparisons are not
/// individual operation-counter events. All fine record reads and spatial candidates are.
pub fn build<R: RoutingStore, F: FlowStore>(
    routing: &mut R,
    flow: &mut F,
    domain: HydrologyDomain,
    nodes: &[AnnualNode],
    leaves: &[LeafNet],
    limits: IndexLimits,
) -> Result<FinalIndex, IndexError<R::Error, F::Error>> {
    let mut admission = Admission {
        limits,
        work: ExtractionBudget {
            remaining: limits.operations,
        },
        areas: u64::from(domain.exported_areas_wide) * u64::from(domain.exported_areas_high),
        records: 0,
        references: 0,
    };
    admission.charge(
        count(nodes.len())?
            .checked_add(count(leaves.len())?)
            .ok_or(IndexError::Limit)?,
    )?;
    let extent = routing.extent();
    if flow.extent() != extent
        || domain.width_cells != extent.width()
        || domain.height_cells != extent.height()
        || domain.exported_areas_wide == 0
        || domain.exported_areas_high == 0
        || domain.exported_areas_wide > domain.width_cells / 512
        || domain.exported_areas_high > domain.height_cells / 512
        || nodes.windows(2).any(|v| v[0].id >= v[1].id)
        || leaves.windows(2).any(|v| v[0].leaf >= v[1].leaf)
    {
        return Err(IndexError::Invalid("domain or authority order"));
    }
    admission.payload()?;
    let rows = saved_rows(routing, flow, nodes, leaves, &mut admission)?;
    admission.charge(admission.records)?;
    let reaches = collect(rows.reaches)?;
    let crossings = collect(rows.crossings)?;
    let catchments: Vec<AnnualCatchment> = collect(rows.catchments)?;
    let mut area_reaches = width_seeds(domain, &reaches, &catchments, &mut admission)?;
    for list in &mut area_reaches {
        add_incident(list, &reaches, extent, &mut admission)?;
    }
    let payload_bytes = admission.payload()?;
    Ok(FinalIndex {
        domain,
        reaches,
        crossings,
        catchments,
        area_reaches,
        operations: limits.operations - admission.work.remaining,
        payload_bytes,
    })
}

/// Saved rows under their canonical identities.
#[derive(Default)]
struct Rows {
    reaches: BTreeMap<ReachId, GlobalReach>,
    crossings: BTreeMap<CrossingId, SharedCrossing>,
    catchments: BTreeMap<CatchmentId, AnnualCatchment>,
}

/// Visits every cell once for its terminal catchment and its saved edges.
fn saved_rows<R: RoutingStore, F: FlowStore>(
    routing: &mut R,
    flow: &mut F,
    nodes: &[AnnualNode],
    leaves: &[LeafNet],
    admission: &mut Admission,
) -> Result<Rows, IndexError<R::Error, F::Error>> {
    let extent = routing.extent();
    let mut rows = Rows::default();
    let mut source_cells = 0_u64;
    let mut owner_cells = 0_u64;
    for at in extent.indices() {
        admission.charge(2)?;
        let terrain = routing.read(at).map_err(IndexError::Routing)?;
        let water = flow.read(at).map_err(IndexError::Flow)?;
        let marine = terrain.is_marine();
        source_cells += u64::from(!marine);
        let receiver = terrain
            .receiver(extent, at)
            .ok_or(IndexError::Invalid("unfinished routing"))?;
        if marine && receiver != Receiver::Stop(OutletKind::MarineEntry) {
            return Err(IndexError::Invalid("marine routing terminal"));
        }
        let contributing = water.metrics.catchment_cells;
        match receiver {
            Receiver::Cell(_) if contributing != 0 => {
                return Err(IndexError::Invalid("nonterminal catchment count"));
            }
            Receiver::Stop(_) if terrain.owner() != Some(at) || (!marine && contributing == 0) => {
                return Err(IndexError::Invalid("terminal catchment ownership"));
            }
            Receiver::Stop(kind) if contributing > 0 => {
                owner_cells = owner_cells
                    .checked_add(u64::from(contributing))
                    .ok_or(IndexError::Limit)?;
                if owner_cells > u64::from(extent.cells()) {
                    return Err(IndexError::Invalid("catchment counts exceed domain"));
                }
                if kind == OutletKind::MarineEntry && !marine {
                    return Err(IndexError::Invalid("nonmarine sea terminal"));
                }
                let row = terminal_catchment(extent, at, kind, &water, nodes, leaves)?;
                admission.insert(
                    &mut rows.catchments,
                    row.catchment,
                    row,
                    "duplicate catchment",
                )?;
            }
            _ => {}
        }
        let batch = extraction::cell(routing, flow, at, &mut admission.work)
            .map_err(IndexError::Extract)?;
        for reach in batch.reaches.into_iter().flatten() {
            admission.insert(&mut rows.reaches, reach.id, reach, "duplicate reach")?;
        }
        for crossing in batch.crossings.into_iter().flatten() {
            admission.insert(
                &mut rows.crossings,
                crossing.id,
                crossing,
                "duplicate crossing",
            )?;
        }
    }
    if owner_cells != source_cells {
        return Err(IndexError::Invalid(
            "catchment count differs from nonmarine sources",
        ));
    }
    Ok(rows)
}

fn terminal_catchment<R, F>(
    extent: Extent,
    at: CellIndex,
    kind: OutletKind,
    water: &FlowRecord,
    nodes: &[AnnualNode],
    leaves: &[LeafNet],
) -> Result<AnnualCatchment, IndexError<R, F>> {
    let catchment = CatchmentId(extent.anchor_key(at));
    let mut row = AnnualCatchment {
        catchment,
        terminal: extent.cell(at),
        contributing_cells: water.metrics.catchment_cells,
        basin: None,
        representative_lake: None,
        potential_spill: None,
        receiving: ReceivingAccount::DomainExport,
    };
    match kind {
        OutletKind::DomainExport => {}
        OutletKind::MarineEntry => row.receiving = ReceivingAccount::Sea,
        OutletKind::ClosedDepression => {
            let id = BasinId(catchment.0);
            let node = nodes
                .binary_search_by_key(&id, |n| n.id)
                .map(|i| &nodes[i])
                .map_err(|_| IndexError::Invalid("missing physical leaf"))?;
            let leaf = leaves
                .binary_search_by_key(&id, |n| n.leaf)
                .map(|i| &leaves[i])
                .map_err(|_| IndexError::Invalid("missing final leaf state"))?;
            if !node.children.is_empty() || water.lake != leaf.lake {
                return Err(IndexError::Invalid("terminal leaf state"));
            }
            let spill = node
                .spill
                .ok_or(IndexError::Invalid("physical leaf lacks spill"))?;
            row.basin = Some(id);
            row.representative_lake = water.lake;
            row.potential_spill = Some(spill);
            row.receiving = spill.receiving;
        }
    }
    Ok(row)
}

/// Lists in every exported area the reaches whose physical half-width, plus a
/// cell for preview and cap rounding, touches it. Hydrology-only fringe rows
/// remain globally saved.
fn width_seeds<R, F>(
    domain: HydrologyDomain,
    reaches: &[GlobalReach],
    catchments: &[AnnualCatchment],
    admission: &mut Admission,
) -> Result<Vec<Vec<usize>>, IndexError<R, F>> {
    let mut area_reaches = Vec::new();
    let areas = usize::try_from(admission.areas).map_err(|_| IndexError::Limit)?;
    area_reaches
        .try_reserve_exact(areas)
        .map_err(|_| IndexError::Limit)?;
    admission.charge(admission.areas)?;
    area_reaches.resize_with(areas, Vec::new);
    for (i, reach) in reaches.iter().enumerate() {
        admission.charge(1)?;
        if catchments
            .binary_search_by_key(&reach.catchment, |c| c.catchment)
            .is_err()
        {
            return Err(IndexError::Invalid(
                "reach owner has no contributing catchment",
            ));
        }
        let radius = if reach.mean_discharge.raw() >= CHANNEL_DISCHARGE {
            hydrology::channel_width_dm(reach.mean_discharge)
                .and_then(|width| width.div_ceil(2000).checked_add(1))
                .ok_or(IndexError::Limit)?
        } else {
            0
        };
        let min_x = reach.from.x.min(reach.to.x).saturating_sub(radius) / 512;
        let min_y = reach.from.y.min(reach.to.y).saturating_sub(radius) / 512;
        let max_x = reach.from.x.max(reach.to.x).saturating_add(radius) / 512;
        let max_y = reach.from.y.max(reach.to.y).saturating_add(radius) / 512;
        for y in min_y..=max_y.min(domain.exported_areas_high - 1) {
            for x in min_x..=max_x.min(domain.exported_areas_wide - 1) {
                admission.charge(1)?;
                admission.reference()?;
                let at = usize::try_from(y * domain.exported_areas_wide + x)
                    .map_err(|_| IndexError::Limit)?;
                let list = &mut area_reaches[at];
                list.try_reserve(1).map_err(|_| IndexError::Limit)?;
                list.push(i);
            }
        }
    }
    Ok(area_reaches)
}

/// Adds the rows that meet an original seed's endpoints. An added row never
/// becomes another seed, so this cannot walk an unbounded downstream network.
fn add_incident<R, F>(
    list: &mut Vec<usize>,
    reaches: &[GlobalReach],
    extent: Extent,
    admission: &mut Admission,
) -> Result<(), IndexError<R, F>> {
    admission.charge(1)?;
    let seeds = std::mem::take(list);
    let mut selected = BTreeSet::new();
    for &i in &seeds {
        admission.charge(1)?;
        selected.insert(i);
    }
    let mut select = |id: ReachId, admission: &mut Admission| {
        admission.charge(1)?;
        if let Ok(ordinal) = reaches.binary_search_by_key(&id, |r| r.id) {
            if !selected.contains(&ordinal) {
                admission.reference()?;
                admission.charge(1)?;
                selected.insert(ordinal);
            }
        }
        Ok(())
    };
    for &i in &seeds {
        admission.charge(1)?;
        for endpoint in [reaches[i].from, reaches[i].to] {
            admission.charge(1)?;
            let at = extent
                .index(endpoint)
                .ok_or(IndexError::Invalid("incident step identity"))?;
            for direction in 0..DIRECTIONS.len() {
                admission.charge(1)?;
                let Some(other) = extent.neighbor(at, direction).map(|n| extent.cell(n)) else {
                    continue;
                };
                for id in [
                    ReachId::from_step(endpoint, other),
                    ReachId::from_step(other, endpoint),
                ] {
                    let id = id.ok_or(IndexError::Invalid("incident step identity"))?;
                    select(id, admission)?;
                }
            }
            let id =
                ReachId::point(endpoint).ok_or(IndexError::Invalid("incident point identity"))?;
            select(id, admission)?;
        }
    }
    admission.charge(count(selected.len())?)?;
    list.try_reserve_exact(selected.len())
        .map_err(|_| IndexError::Limit)?;
    list.extend(selected);
    Ok(())
}

impl FinalIndex {
    /// Exact selected global ordinals for one exported area; no neighboring output is read.
    pub fn area(&self, area: AreaCoord) -> Option<&[usize]> {
        let x = u32::try_from(area.x).ok()?;
        let y = u32::try_from(area.y).ok()?;
        if x >= self.domain.exported_areas_wide || y >= self.domain.exported_areas_high {
            return None;
        }
        let at = usize::try_from(
            y.checked_mul(self.domain.exported_areas_wide)?
                .checked_add(x)?,
        )
        .ok()?;
        self.area_reaches.get(at).map(Vec::as_slice)
    }
}
