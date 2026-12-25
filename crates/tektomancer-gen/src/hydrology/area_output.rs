//! Compose an exported area from immutable prepared cells and completed shared authority.
#![deny(missing_docs)]

use super::extraction::{self, ExtractionBudget, OwnedChannelCell};
use super::final_index::FinalIndex;
use super::fine_flow::{FlowRecord, FlowStore};
use super::local_rivers;
use super::prepared_codec::PreparedTile;
use super::routing::{CellIndex, CellRecord, RoutingStore};
use super::types::PreparedTerrain;
use crate::area::fields9;
use crate::area::shared_compose::{self, SolvedCell};
use std::collections::BTreeMap;
use std::convert::Infallible;
use tektomancer_core::formats::hydrology::MODEL_REVISION;
use tektomancer_core::hydrology::{
    AnnualCatchment, AreaHydrologyContext, BasinId, CatchmentId, ChannelEdge, CrossingId,
    GlobalLake, GlobalReach, ReceivingAccount, SharedCrossing, CHANNEL_DISCHARGE, YEAR_SECONDS,
};
use tektomancer_core::{AreaCells, AreaObjects, DischargeMilli, GlobalCell};

const CELLS: usize = 512 * 512;

/// Own composition admission; final encoding and borrowed shared stores reserve separately.
#[derive(Debug, Clone, Copy)]
pub struct AreaLimits {
    /// Own prepared copies, solved cells, local objects and context/index overlap.
    pub ram_bytes: u64,
    /// Actual source reads, extraction work and context/geometry visits.
    pub operations: u64,
    /// Maximum total copied context rows, no greater than the saved decoder limit.
    pub context_records: u32,
    /// Maximum physical D8 edges, no greater than the saved renderer/decoder limit.
    pub channels: u32,
}

/// Typed original read failure, invalid completed authority or explicit admission failure.
#[derive(Debug, thiserror::Error)]
pub enum AreaError<R, F> {
    /// Physical routing source failed.
    #[error("area output terrain read failed")]
    Routing(#[source] R),
    /// Completed physical flow/metrics source failed.
    #[error("area output flow read failed")]
    Flow(#[source] F),
    /// Saved local channel authority failed.
    #[error("area output channel extraction failed")]
    Extract(#[source] extraction::ExtractError<R, F>),
    /// Physical terrain/lake cell composition failed.
    #[error(transparent)]
    Compose(#[from] shared_compose::ComposeError),
    /// Disjoint local course assembly failed.
    #[error("area output local river assembly failed")]
    Rivers(#[source] local_rivers::LocalRiverError<Infallible>),
    /// Prepared, indexed and physical authorities disagree.
    #[error("invalid shared area output: {0}")]
    Invalid(&'static str),
    /// Checked allocation, RAM, record, width or work bound failed.
    #[error("shared area output resource limit")]
    Limit,
}

/// Conservative own payload including local-river construction and context map conversion.
#[must_use]
pub fn required_ram(channel_cells: u64, context_rows: u64, channels: u64) -> Option<u64> {
    (64_u64 * 1024 * 1024)
        .checked_add(channel_cells.checked_mul(640)?)?
        .checked_add(context_rows.checked_mul(512)?)?
        .checked_add(channels.checked_mul(128)?)
}

struct Context<'a> {
    index: &'a FinalIndex,
    global_lakes: &'a [GlobalLake],
    limits: AreaLimits,
    work: ExtractionBudget,
    owned: u64,
    reaches: Vec<GlobalReach>,
    lakes: BTreeMap<BasinId, GlobalLake>,
    catchments: BTreeMap<CatchmentId, AnnualCatchment>,
    crossings: BTreeMap<CrossingId, SharedCrossing>,
    channels: BTreeMap<(GlobalCell, GlobalCell), ChannelEdge>,
}
impl Context<'_> {
    fn charge<R, F>(&mut self, n: u64) -> Result<(), AreaError<R, F>> {
        self.work.remaining = self.work.remaining.checked_sub(n).ok_or(AreaError::Limit)?;
        Ok(())
    }
    fn admit<R, F>(
        &self,
        extra_rows: u64,
        extra_owned: u64,
        extra_channels: u64,
    ) -> Result<(), AreaError<R, F>> {
        let rows = u64::try_from(
            self.reaches.len() + self.lakes.len() + self.catchments.len() + self.crossings.len(),
        )
        .map_err(|_| AreaError::Limit)?
        .checked_add(extra_rows)
        .ok_or(AreaError::Limit)?;
        let channels = u64::try_from(self.channels.len())
            .map_err(|_| AreaError::Limit)?
            .checked_add(extra_channels)
            .ok_or(AreaError::Limit)?;
        let owned = self
            .owned
            .checked_add(extra_owned)
            .ok_or(AreaError::Limit)?;
        if rows > u64::from(self.limits.context_records)
            || channels > u64::from(self.limits.channels)
            || owned > CELLS as u64
            || required_ram(owned, rows, channels).is_none_or(|b| b > self.limits.ram_bytes)
        {
            return Err(AreaError::Limit);
        }
        Ok(())
    }
    fn lake<R, F>(&mut self, id: BasinId) -> Result<(), AreaError<R, F>> {
        self.charge(1)?;
        if self.lakes.contains_key(&id) {
            return Ok(());
        }
        let i = self
            .global_lakes
            .binary_search_by_key(&id, |l| l.basin)
            .map_err(|_| AreaError::Invalid("missing connected lake"))?;
        self.admit(1, 0, 0)?;
        self.lakes.insert(id, self.global_lakes[i].clone());
        Ok(())
    }
    fn catchment<R, F>(&mut self, id: CatchmentId) -> Result<(), AreaError<R, F>> {
        self.charge(1)?;
        if self.catchments.contains_key(&id) {
            return Ok(());
        }
        let i = self
            .index
            .catchments
            .binary_search_by_key(&id, |c| c.catchment)
            .map_err(|_| AreaError::Invalid("missing catchment"))?;
        let row = self.index.catchments[i].clone();
        if let Some(lake) = row.representative_lake {
            self.lake(lake)?;
        }
        self.admit(1, 0, 0)?;
        self.catchments.insert(id, row);
        Ok(())
    }
    fn reach<R, F>(&mut self, ordinal: usize) -> Result<(), AreaError<R, F>> {
        self.charge(1)?;
        let row = self
            .index
            .reaches
            .get(ordinal)
            .cloned()
            .ok_or(AreaError::Invalid("area reach ordinal"))?;
        if self.reaches.last().is_some_and(|r| r.id >= row.id) {
            return Err(AreaError::Invalid("area reach order"));
        }
        self.catchment(row.catchment)?;
        if let ReceivingAccount::Lake(id) = row.receiving {
            if self
                .global_lakes
                .binary_search_by_key(&id, |l| l.basin)
                .is_ok()
            {
                self.lake(id)?;
            } else {
                self.catchment(CatchmentId(id.0))?;
            }
        }
        if let Some(id) = extraction::crossing_id(row.from, row.to) {
            let at = self
                .index
                .crossings
                .binary_search_by_key(&id, |c| c.id)
                .map_err(|_| AreaError::Invalid("missing shared crossing"))?;
            let crossing = &self.index.crossings[at];
            if crossing.reach != row.id {
                return Err(AreaError::Invalid("crossing reach identity"));
            }
            self.admit(1, 0, 0)?;
            if self.crossings.insert(id, crossing.clone()).is_some() {
                return Err(AreaError::Invalid("duplicate copied crossing"));
            }
        }
        if row.from != row.to && row.mean_discharge.raw() >= CHANNEL_DISCHARGE {
            let channel = extraction::channel_edge(row.from, row.to, row.mean_discharge)
                .ok_or(AreaError::Limit)?;
            self.admit(0, 0, 1)?;
            let steps = (row.from, row.to);
            if self.channels.insert(steps, channel).is_some() {
                return Err(AreaError::Invalid("duplicate physical geometry"));
            }
        }
        self.admit(1, 0, 0)?;
        self.reaches.try_reserve(1).map_err(|_| AreaError::Limit)?;
        self.reaches.push(row);
        Ok(())
    }
    /// The final water of one cell, with its height above the drainage it reaches.
    fn water<R: RoutingStore, F: FlowStore>(
        &mut self,
        routing: &mut R,
        flow: &mut F,
        at: CellIndex,
        terrain: CellRecord,
        row: FlowRecord,
    ) -> Result<SolvedCell, AreaError<R::Error, F::Error>> {
        let mut water = SolvedCell {
            marine: terrain.is_marine(),
            lake: row.lake,
            ..SolvedCell::default()
        };
        if let Some(lake) = row.lake {
            self.lake(lake)?;
            if self
                .lakes
                .get(&lake)
                .is_none_or(|global| global.surface.raw() != row.surface_mm)
            {
                return Err(AreaError::Invalid("flow/global lake surface disagreement"));
            }
        }
        if water.marine || water.lake.is_some() {
            return Ok(water);
        }
        water.drainage_cells = row.metrics.drainage_cells;
        water.discharge = DischargeMilli::new(row.metrics.scalar_annual / YEAR_SECONDS);
        water.order = row.metrics.order;
        let Some(reference) = row.metrics.hand_at else {
            return Ok(water);
        };
        if reference == at {
            water.hand_mm = 0;
            return Ok(water);
        }
        self.charge(2)?;
        let reference_terrain = routing.read(reference).map_err(AreaError::Routing)?;
        let channel = flow.read(reference).map_err(AreaError::Flow)?;
        // A recipe-9 reference may be standing water (review 3.2-6): height is
        // then measured to the lake surface or to sea level, and no channel
        // discharge applies.
        let (height, q) = if reference_terrain.is_marine() {
            (0, 0)
        } else if channel.lake.is_some() {
            (channel.surface_mm, 0)
        } else {
            let q = channel.metrics.scalar_annual / YEAR_SECONDS;
            if q < CHANNEL_DISCHARGE {
                return Err(AreaError::Invalid("HAND reference is not a channel"));
            }
            (reference_terrain.height(), q)
        };
        water.hand_mm = u32::try_from((i64::from(terrain.height()) - i64::from(height)).max(0))
            .map_err(|_| AreaError::Limit)?;
        water.hand_discharge = DischargeMilli::new(q);
        Ok(water)
    }
}

fn reserve<T, R, F>(count: usize) -> Result<Vec<T>, AreaError<R, F>> {
    let mut out = Vec::new();
    out.try_reserve_exact(count).map_err(|_| AreaError::Limit)?;
    Ok(out)
}
fn values<K, V, R, F>(map: BTreeMap<K, V>) -> Result<Vec<V>, AreaError<R, F>> {
    let mut out = reserve(map.len())?;
    out.extend(map.into_values());
    Ok(out)
}

/// Build one final area without local routing, source recomputation or neighbor area reads.
/// The caller keeps private prepared/routing/flow readers and the shared index alive.
/// Final encoding validates the saved record limits before any completion manifest exists.
///
/// Recipe 9 and later read slope, aspect and wetness across the area's edges
/// from a three-cell halo of the shared routing and flow stores (review 3.2-5;
/// logic/02 §recipe 9 fields).
/// Earlier recipes and legacy terrain (`0`) keep the tile-local fields byte
/// for byte.
pub fn compose_recipe<R: RoutingStore, F: FlowStore>(
    tile: &PreparedTile,
    routing: &mut R,
    flow: &mut F,
    index: &FinalIndex,
    lakes: &[GlobalLake],
    limits: AreaLimits,
    recipe: u16,
) -> Result<(AreaCells, AreaObjects), AreaError<R::Error, F::Error>> {
    let extent = routing.extent();
    let valid = tile.valid();
    if u64::try_from(lakes.len()).map_err(|_| AreaError::Limit)? > limits.operations {
        return Err(AreaError::Limit);
    }
    if flow.extent() != extent
        || index.domain.width_cells != extent.width()
        || index.domain.height_cells != extent.height()
        || index.domain.exported_areas_wide > extent.width() / 512
        || index.domain.exported_areas_high > extent.height() / 512
        || valid.width != 512
        || valid.height != 512
        || tile.cells().len() != CELLS
        || limits.context_records > 1_048_576
        || limits.channels > 262144
        || lakes.windows(2).any(|l| l[0].basin >= l[1].basin)
    {
        return Err(AreaError::Invalid(
            "shape, schema limits or connected lake order",
        ));
    }
    let relevant = index
        .area(tile.area())
        .ok_or(AreaError::Invalid("area is not exported"))?;
    let mut context = Context {
        index,
        global_lakes: lakes,
        limits,
        work: ExtractionBudget {
            remaining: limits.operations,
        },
        owned: 0,
        reaches: Vec::new(),
        lakes: BTreeMap::new(),
        catchments: BTreeMap::new(),
        crossings: BTreeMap::new(),
        channels: BTreeMap::new(),
    };
    context.admit(0, 0, 0)?;
    context.charge(u64::try_from(lakes.len()).map_err(|_| AreaError::Limit)?)?;
    let ax = u32::try_from(tile.area().x).map_err(|_| AreaError::Invalid("negative area"))? * 512;
    let ay = u32::try_from(tile.area().y).map_err(|_| AreaError::Invalid("negative area"))? * 512;
    let mut prepared = PreparedTerrain {
        area: tile.area(),
        valid,
        heights: reserve(CELLS)?,
        annual_rain: reserve(CELLS)?,
        temperature_base_centi: reserve(CELLS)?,
    };
    let mut solved = reserve(CELLS)?;
    let mut owned: Vec<OwnedChannelCell> = Vec::new();
    for (i, cell) in tile.cells().iter().enumerate() {
        context.charge(2)?;
        let raw = u32::try_from(i).map_err(|_| AreaError::Limit)?;
        let at = extent
            .index(GlobalCell {
                x: ax + raw % 512,
                y: ay + raw / 512,
            })
            .ok_or(AreaError::Invalid("prepared coordinate"))?;
        let terrain = routing.read(at).map_err(AreaError::Routing)?;
        let row = flow.read(at).map_err(AreaError::Flow)?;
        if terrain.height() != cell.height.raw() {
            return Err(AreaError::Invalid("prepared physical height disagreement"));
        }
        prepared.heights.push(cell.height);
        prepared.annual_rain.push(cell.annual_rain);
        prepared
            .temperature_base_centi
            .push(cell.temperature_base_centi);
        solved.push(context.water(routing, flow, at, terrain, row)?);
        let batch =
            extraction::cell(routing, flow, at, &mut context.work).map_err(AreaError::Extract)?;
        if let Some(channel) = batch.owned {
            context.admit(0, 1, 0)?;
            owned.try_reserve(1).map_err(|_| AreaError::Limit)?;
            owned.push(channel);
            context.owned += 1;
        }
    }
    for &ordinal in relevant {
        context.reach(ordinal)?;
    }
    let row_count = u64::try_from(
        context.reaches.len()
            + context.lakes.len()
            + context.catchments.len()
            + context.crossings.len()
            + context.channels.len(),
    )
    .map_err(|_| AreaError::Limit)?;
    context.charge(
        row_count
            .checked_add(CELLS as u64)
            .ok_or(AreaError::Limit)?,
    )?;
    let local_count = u32::try_from(owned.len()).map_err(|_| AreaError::Limit)?;
    let rivers = local_rivers::compose(
        tile.area(),
        owned.into_iter().map(Ok::<_, Infallible>),
        local_count,
        local_rivers::required_ram(local_count).ok_or(AreaError::Limit)?,
    )
    .map_err(AreaError::Rivers)?;
    let halo = if recipe >= 9 {
        Some(halo(
            routing,
            flow,
            (ax, ay),
            (&prepared, &solved),
            &mut context,
        )?)
    } else {
        None
    };
    let copied_lakes: Vec<GlobalLake> = values(context.lakes)?;
    let (cells, local_lakes) = shared_compose::compose_shared_with(
        &prepared,
        &solved,
        &copied_lakes,
        shared_compose::required_ram(copied_lakes.len()).ok_or(AreaError::Limit)?,
        halo.as_ref(),
    )?;
    Ok((
        cells,
        AreaObjects {
            channel_edges: values(context.channels)?,
            rivers,
            lakes: local_lakes,
            global: AreaHydrologyContext {
                model_revision: MODEL_REVISION,
                reaches: context.reaches,
                lakes: copied_lakes,
                catchments: values(context.catchments)?,
                crossings: values(context.crossings)?,
            },
        },
    ))
}

/// The area's cells and a [`fields9::HALO`]-cell ring around them: the
/// area's own from its prepared and solved rows, the ring read from the
/// shared stores, coordinates clamped into the modeled domain.
fn halo<R: RoutingStore, F: FlowStore>(
    routing: &mut R,
    flow: &mut F,
    (ax, ay): (u32, u32),
    (prepared, solved): (&PreparedTerrain, &[SolvedCell]),
    context: &mut Context<'_>,
) -> Result<fields9::Halo, AreaError<R::Error, F::Error>> {
    let extent = routing.extent();
    let mut h = fields9::Halo::new();
    let r = fields9::HALO;
    for y in -r..512 + r {
        for x in -r..512 + r {
            let slot = fields9::Halo::at(x, y);
            if (0..512).contains(&x) && (0..512).contains(&y) {
                let i = usize::try_from(y * 512 + x).map_err(|_| AreaError::Limit)?;
                let w = solved[i];
                h.heights[slot] = prepared.heights[i].raw();
                h.land[slot] = !w.marine && w.lake.is_none();
                h.drainage[slot] = if h.land[slot] { w.drainage_cells } else { 0 };
                continue;
            }
            context.charge(2)?;
            let at = extent
                .index(GlobalCell {
                    x: ax.saturating_add_signed(x).min(extent.width() - 1),
                    y: ay.saturating_add_signed(y).min(extent.height() - 1),
                })
                .ok_or(AreaError::Invalid("halo coordinate"))?;
            let terrain = routing.read(at).map_err(AreaError::Routing)?;
            let row = flow.read(at).map_err(AreaError::Flow)?;
            h.heights[slot] = terrain.height();
            h.land[slot] = !terrain.is_marine() && row.lake.is_none();
            h.drainage[slot] = if h.land[slot] {
                row.metrics.drainage_cells
            } else {
                0
            };
        }
    }
    Ok(h)
}
