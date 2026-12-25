//! The feature index and the areas composed from it, over islands that lie
//! across area borders (logic/02 steps 6 and 7).
use super::*;
use crate::golden;
use crate::hydrology::annual::LeafNet;
use crate::hydrology::area_output::{compose_recipe, AreaLimits};
use crate::hydrology::extraction::CellEnd;
use crate::hydrology::final_index::{self, FinalIndex, IndexLimits};
use crate::hydrology::local_rivers;
use crate::hydrology::prepared_codec::{decode_prepared, encode_prepared, PreparedTile};
use crate::hydrology::routing::anchor_cell;
use rand_chacha::ChaCha8Rng;
use rand_core::{RngCore, SeedableRng};
use std::sync::{LazyLock, Mutex, MutexGuard};
use tektomancer_core::hydrology::{AnnualCatchment, HydrologyDomain, SharedCrossing};
use tektomancer_core::{encode_cells, encode_objects, AreaCoord, DischargeMilli, Terminus};

/// Four areas and one more column and row of cells.
const SIDE: u32 = 1_025;

/// Rainy islands of rough ground: one falls north-west over the corner where
/// the four areas meet, two lie over the last exported column and row.
fn islands() -> MutexGuard<'static, Chain> {
    static ISLANDS: LazyLock<Mutex<Chain>> = LazyLock::new(|| {
        let mut rng = ChaCha8Rng::seed_from_u64(9);
        let mut world = World::sea(SIDE, SIDE, 60_000, 2_000_000);
        for (i, bed) in (0..).zip(&mut world.bed) {
            let (x, y) = (i % SIDE, i / SIDE);
            let rough = 1 + (rng.next_u32() % 14) as i32;
            if x.abs_diff(511).max(y.abs_diff(511)) < 12 {
                *bed = 3 * (x + y) as i32 - 2_994 + rough;
            } else if x.max(y) > 1_019 && x.min(y).abs_diff(300) < 4 {
                *bed = rough;
            }
        }
        world.physics = SolvePhysics::for_recipe(9);
        Mutex::new(world.solve())
    });
    // A failed test leaves the stores as they were.
    ISLANDS.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the index and an area are made from beside the stores, in which
/// `record` and `row` replace one cell for one run.
#[derive(Clone)]
struct Tables {
    domain: HydrologyDomain,
    nodes: Vec<AnnualNode>,
    leaves: Vec<LeafNet>,
    index_caps: IndexLimits,
    reaches: Vec<GlobalReach>,
    crossings: Vec<SharedCrossing>,
    catchments: Vec<AnnualCatchment>,
    area_reaches: Vec<Vec<usize>>,
    lakes: Vec<GlobalLake>,
    tiles: Vec<Arc<PreparedTile>>,
    area_caps: AreaLimits,
    record: (usize, CellRecord),
    row: (usize, FlowRecord),
}
impl Tables {
    /// The islands' tables before the index, with their first cell of `row`.
    fn new(c: &Chain, row: usize) -> Self {
        Self {
            domain: HydrologyDomain {
                width_cells: SIDE,
                height_cells: SIDE,
                exported_areas_wide: 2,
                exported_areas_high: 2,
            },
            nodes: c.nodes.clone(),
            leaves: c.annual.leaf_net.clone(),
            index_caps: ample! { IndexLimits: ram_bytes records area_references operations },
            reaches: vec![],
            crossings: vec![],
            catchments: vec![],
            area_reaches: vec![],
            lakes: c.lakes.clone(),
            tiles: vec![],
            area_caps: ample! { AreaLimits: ram_bytes operations;
            context_records 1_048_576, channels 262_144 },
            record: (row, c.routing.records[row]),
            row: (row, c.flow.rows[row]),
        }
    }
    fn index(&mut self, c: &mut Chain) -> Outcome<FinalIndex> {
        self.swap(c);
        let (routing, flow, caps) = (&mut c.routing, &mut c.flow, self.index_caps);
        let (nodes, leaves) = (&self.nodes, &self.leaves);
        let built = final_index::build(routing, flow, self.domain, nodes, leaves, caps);
        self.swap(c);
        Ok(built?)
    }
    fn swap(&mut self, c: &mut Chain) {
        std::mem::swap(&mut self.record.1, &mut c.routing.records[self.record.0]);
        std::mem::swap(&mut self.row.1, &mut c.flow.rows[self.row.0]);
    }
    fn indexed(mut self, c: &mut Chain) -> Self {
        let index = self.index(c).unwrap();
        (self.reaches, self.crossings) = (index.reaches, index.crossings);
        (self.catchments, self.area_reaches) = (index.catchments, index.area_reaches);
        self
    }
    /// The first tile composed under a recipe, as its files hold it.
    fn area(&mut self, c: &mut Chain, recipe: u16) -> Outcome<Vec<u8>> {
        let index = FinalIndex {
            domain: self.domain,
            reaches: self.reaches.clone(),
            crossings: self.crossings.clone(),
            catchments: self.catchments.clone(),
            area_reaches: self.area_reaches.clone(),
            operations: 0,
            payload_bytes: 0,
        };
        self.swap(c);
        let (routing, flow, caps) = (&mut c.routing, &mut c.flow, self.area_caps);
        let (tile, lakes) = (&self.tiles[0], &self.lakes);
        let made = compose_recipe(tile, routing, flow, &index, lakes, caps, recipe);
        self.swap(c);
        let (cells, objects) = made?;
        Ok([encode_cells(&cells), encode_objects(&objects)?].concat())
    }
}

/// The prepared tile of one area, or a part of it.
fn tile(world: &World, x: u32, y: u32, width: u16, height: u16) -> Arc<PreparedTile> {
    let mut t = prepared::terrain(width, height);
    t.area = AreaCoord::new(x as i32, y as i32);
    (t.valid.boundary.north, t.valid.boundary.west) = (y == 0, x == 0);
    for (i, height) in (0..).zip(&mut t.heights) {
        let at = ((y * 512 + i / 512) * SIDE + x * 512 + i % 512) as usize;
        *height = HeightMm::new(world.bed[at]);
        t.temperature_base_centi[i as usize] = (at % 3_000) as i32 - 500;
    }
    let bytes = encode_prepared(&t).unwrap();
    Arc::new(decode_prepared(t.area, t.valid, &bytes).unwrap())
}

#[test]
fn the_feature_index_is_pinned() {
    let mut c = islands();
    let index = Tables::new(&c, 0).index(&mut c).unwrap();
    for (x, y) in [(-1, 0), (0, -1), (2, 0), (0, 2)] {
        assert_eq!(index.area(AreaCoord::new(x, y)), None);
    }
    let area = |(x, y)| index.area(AreaCoord::new(x, y)).unwrap();
    let areas = [(0, 0), (1, 0), (0, 1), (1, 1)].map(area);
    let sizes = areas.map(<[usize]>::len);
    assert_eq!((index.reaches.len(), sizes), (180, [87, 79, 70, 53]));
    let mut tables = encoded(&index.reaches);
    tables.extend(encoded(&index.crossings));
    tables.extend(encoded(&index.catchments));
    tables.extend(areas.concat().into_iter().flat_map(usize::to_le_bytes));
    golden::check("hydrology_index", [("islands".to_owned(), tables)]);
}

/// A marine record that ends in a depression instead of the sea.
fn closed_sea() -> CellRecord {
    let mut row = CellRecord::prepared(-1, true).encode();
    row[4..13].copy_from_slice(&[0, 0, 0, 0, 5, 0, 0, 0, 8]);
    CellRecord::decode(row, Extent::new(SIDE, SIDE).unwrap(), cell(5)).unwrap()
}

#[test]
fn the_index_checks_its_tables_and_stores() {
    let mut c = islands();
    let pit = anchor_cell(c.annual.leaf_net[0].leaf.0);
    let mut valid = Tables::new(&c, (pit.y * SIDE + pit.x) as usize);
    let index = valid.index(&mut c).unwrap();
    let used = (index.payload_bytes, index.operations);
    assert_eq!(used, (281_184, 3_192_617));
    valid.index_caps = IndexLimits {
        ram_bytes: used.0,
        records: 180 + 14 + 141,
        area_references: 87 + 79 + 70 + 53,
        operations: used.1,
    };
    let changes = changes! { t: Tables =>
        "resource limit": t.index_caps.ram_bytes -= 1, t.index_caps.records -= 1,
            t.index_caps.area_references -= 1, t.index_caps.operations -= 1,
            t.index_caps.operations = 0;
        "domain or authority order": t.domain.width_cells += 1, t.domain.height_cells += 1,
            t.domain.exported_areas_wide = 0, t.domain.exported_areas_high = 0,
            t.domain.exported_areas_wide = 3, t.domain.exported_areas_high = 3,
            t.nodes.extend(t.nodes.last().cloned()), t.leaves.extend(t.leaves.last().cloned());
        "unfinished routing": t.record.1 = CellRecord::prepared(9, false);
        "marine routing terminal": t.record = (5, closed_sea());
        "missing physical leaf": t.nodes.remove(0);
        "missing final leaf state": t.leaves.remove(0);
        "terminal leaf state": t.leaves[0].lake = Some(BasinId(9)), t.nodes[0].children = 0..1;
        "physical leaf lacks spill": t.nodes[0].spill = None;
        "terminal catchment ownership": t.row.1.metrics.catchment_cells = 0;
        "catchment counts exceed domain": t.row.1.metrics.catchment_cells = 2_000_000;
        "catchment count differs from nonmarine sources": t.row.1.metrics.catchment_cells += 1;
        "unfinished neighbor": t.row.1.visited = false;
    };
    refuses(&valid, |t| t.index(&mut c), changes);
}

#[test]
fn composed_areas_are_pinned() {
    let mut c = islands();
    let mut tables = Tables::new(&c, 0).indexed(&mut c);
    let mut cases = Vec::new();
    for (x, y) in [(0, 0), (1, 1)] {
        tables.tiles = vec![tile(&c.world, x, y, 512, 512)];
        for recipe in [8, 9] {
            let area = tables.area(&mut c, recipe).unwrap();
            cases.push((format!("{x},{y} recipe {recipe}"), area));
        }
    }
    golden::check("hydrology_areas", cases);
}

#[test]
fn a_composed_area_checks_index_lakes_and_flow() {
    let mut c = islands();
    let lake = |i: &usize| *i as u32 % SIDE < 512 && c.flow.rows[*i].lake.is_some();
    let wet = (0..).find(lake).unwrap();
    let mut valid = Tables::new(&c, wet).indexed(&mut c);
    valid.tiles = vec![
        tile(&c.world, 0, 0, 512, 512),
        tile(&c.world, 0, 0, 511, 512),
        tile(&c.world, 0, 0, 512, 511),
    ];
    valid.area_caps = AreaLimits {
        ram_bytes: 67_209_728,
        operations: 1_067_899,
        context_records: 114,
        channels: 87,
    };
    let changes = changes! { t: Tables =>
        "resource limit": t.area_caps.ram_bytes -= 1, t.area_caps.operations -= 1,
            t.area_caps.context_records -= 1, t.area_caps.channels -= 1, t.area_caps.operations = 0;
        "shape, schema limits or connected lake order": t.domain.width_cells += 1,
            t.domain.height_cells += 1, t.domain.exported_areas_wide = 3,
            t.domain.exported_areas_high = 3, t.area_caps.context_records = 1_048_577,
            t.area_caps.channels = 262_145, t.lakes[1] = t.lakes[0].clone(),
            t.tiles.swap(0, 1), t.tiles.swap(0, 2);
        "area is not exported": t.area_reaches.clear();
        "missing connected lake": t.lakes.clear();
        "missing catchment": t.catchments.clear();
        "area reach ordinal": t.area_reaches[0].push(999);
        "area reach order": t.area_reaches[0].reverse();
        "missing shared crossing": t.crossings.clear();
        "crossing reach identity": t.crossings.iter_mut().for_each(|x| x.reach.0 += 1);
        "flow/global lake surface disagreement": t.row.1.surface_mm += 1;
    };
    refuses(&valid, |t| t.area(&mut c, 9), changes);
}

type Local = (AreaCoord, Vec<Result<OwnedChannelCell, Cut>>, u32, u64);

/// A stream of four cells that begins at 2,0 and ends in the sea.
#[test]
fn local_rivers_are_numbered_and_linked() {
    let c = World::draw("9 8 7 6 5 4 0", 60_000, 9).solve();
    let rows = c.owned.into_iter().map(Ok).collect();
    let ram = 4 * 512 + 4_096 + 4 * 512 * 512;
    let mut valid = (AreaCoord::new(0, 0), rows, 4, ram);
    let run = |l: &mut Local| local_rivers::compose(l.0, l.1.clone(), l.2, l.3);
    let rivers = run(&mut valid).unwrap();
    let rivers: Vec<_> = rivers.iter().map(|r| (r.id, r.feeds, r.ends)).collect();
    let feeds = |id| (id, Some(id + 1), Terminus::Junction);
    let last = (4, None, Terminus::Sea);
    assert_eq!(rivers, [feeds(1), feeds(2), feeds(3), last]);
    let changes = changes! { l: Local =>
        "negative area": l.0.x = -1, l.0.y = -1;
        "resource limit": l.2 = 262_145, l.3 -= 1;
        "cut": l.1[3] = Err(Cut);
        "owned cell extent/count/metrics": l.2 = 3, l.0.x = 1, l.0.y = 1,
            l.1[0].as_mut().unwrap().order = 0, l.1[0].as_mut().unwrap().width_dm = 0,
            l.1[0].as_mut().unwrap().discharge = DischargeMilli::new(39);
        "source or target identity": l.1[0].as_mut().unwrap().at.x += 1,
            l.1[0].as_mut().unwrap().to.x += 1;
        "owned course order or overlap": l.1.swap(0, 1), l.1[1] = l.1[0];
        "empty dry junction": l.1[0].as_mut().unwrap().end =
            CellEnd::Junction { at: place(3, 0), branches: 0 };
        "missing owned cells": l.1.pop();
        "": l.1[0].as_mut().unwrap().discharge = DischargeMilli::new(40),
            l.1[0].as_mut().unwrap().end = CellEnd::Junction { at: place(3, 0), branches: 2 };
        "missing or self local feed": (l.1.drain(1..2), l.2 -= 1);
    };
    refuses(&valid, run, changes);
}
