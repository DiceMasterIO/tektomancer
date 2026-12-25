//! Whole solves of small worlds: pinned outputs, and what must hold of any.
use super::*;
use crate::golden;
use crate::hydrology::extraction::CellEnd;
use crate::hydrology::routing::anchor_cell;
use crate::orchestrator::flow_disk;
use rand_chacha::ChaCha8Rng;
use rand_core::{RngCore, SeedableRng};
use std::collections::BTreeMap;

impl Chain {
    /// What the stages store, as they store it.
    fn outputs(&self) -> [Vec<u8>; 5] {
        let extent = self.world.extent;
        let (mut routes, mut flow) = (Vec::new(), Vec::new());
        for (r, f) in self.routing.records.iter().zip(&self.flow.rows) {
            routes.extend(r.encode());
            flow.extend(flow_disk::encode_record(*f, extent).unwrap());
        }
        let mut basins = self.elders.clone();
        basins.extend(encoded(&self.basins));
        basins.extend(encoded(&self.children));
        let mut reaches = [encoded(&self.reaches), encoded(&self.channels)].concat();
        for o in &self.owned {
            let end = match o.end {
                CellEnd::Sea => 0,
                CellEnd::Lake => 1,
                CellEnd::Basin => 2,
                CellEnd::DomainExport => 3,
                CellEnd::Junction { branches, .. } => 3 + branches,
            };
            reaches.extend(o.reach.0.to_le_bytes());
            reaches.extend([o.order, end]);
        }
        let mut lakes = encoded(&self.lakes);
        for l in &self.annual.leaf_net {
            lakes.extend(l.marginal_cost.0.to_le_bytes());
            lakes.extend(l.net_litres.to_le_bytes());
            lakes.push(l.lake.is_some().into());
        }
        [routes, basins, lakes, flow, reaches]
    }

    /// Checks against the map alone what must hold of any solve.
    fn audit(&self) {
        let (extent, bed, rows) = (self.world.extent, &self.world.bed, &self.flow.rows);
        let near = |i: usize| extent.neighbors(cell(i as u32)).map(|n| n.raw() as usize);
        // The way out of a cell climbs to the least of all highest points on
        // the way to the rim. The sea is where it never climbs above zero.
        let mut pass = vec![i32::MAX; bed.len()];
        loop {
            let before = pass.clone();
            for (i, &height) in bed.iter().enumerate() {
                let inland = !extent.on_rim(extent.cell(cell(i as u32)));
                let out = near(i).map(|n| pass[n]).min().filter(|_| inland);
                pass[i] = out.map_or(height, |out| out.max(height));
            }
            if before == pass {
                break;
            }
        }
        let sea = |i: usize| pass[i] <= 0;
        for leaf in &self.annual.leaf_net {
            let find = |id| self.basins.iter().find(|b| b.id == id).unwrap();
            let mut basin = find(leaf.leaf);
            while let Some(parent) = basin.parent {
                basin = find(parent);
            }
            let at = extent.index(anchor_cell(leaf.leaf.0)).unwrap();
            assert_eq!(basin.spill.unwrap().sill.raw(), pass[at.raw() as usize]);
        }
        // Water stands level, behind higher ground, and in one lake where it
        // meets; what cells and lakes take in, they lose or pass on, downhill.
        let mut kept = BTreeMap::<_, i128>::new();
        let holds = |i: usize| rows[i].lake.ok_or(i);
        let head = |i: usize| rows[i].lake.map_or(bed[i], |_| rows[i].surface_mm);
        for i in 0..bed.len() {
            assert_eq!(self.routing.records[i].is_marine(), sea(i));
            let source = self.source(cell(i as u32));
            let mut loss = source.land_loss.0 + source.marginal.0;
            if rows[i].lake.is_some() {
                loss = source.evaporation.0 + source.marginal.0;
                assert!(head(i) > bed[i] && !sea(i) && head(i) <= pass[i].max(bed[i] + 1));
                let shore = |n| holds(n) == holds(i) || !sea(n) && bed[n] >= head(i);
                assert!(near(i).all(shore));
            }
            let net = source.precipitation.0 as i128 - loss as i128;
            *kept.entry(holds(i)).or_default() += net;
        }
        for flow in &self.edges_out {
            let from = extent.index(flow.from).unwrap().raw() as usize;
            *kept.entry(holds(from)).or_default() -= flow.annual.0 as i128;
            if let FlowTarget::Cell(to) = flow.to {
                let to = extent.index(to).unwrap().raw() as usize;
                *kept.entry(holds(to)).or_default() += flow.annual.0 as i128;
                assert!(head(from) >= head(to) && holds(from) != holds(to));
            }
        }
        assert!(kept.values().all(|&litres| litres == 0));
        let counted: u32 = rows.iter().map(|r| r.metrics.catchment_cells).sum();
        assert_eq!(counted as usize, pass.iter().filter(|&&p| p > 0).count());
    }
}

/// Worlds of 1 to 121 cells with many equal heights, some a bowl and some partly
/// below the sea, under climates from no rain to more than can evaporate.
fn random_worlds() -> impl Iterator<Item = World> {
    let mut rng = ChaCha8Rng::seed_from_u64(42);
    let mut pick = move |n: u32| rng.next_u32() % n;
    let climates = [(0, 70), (900, 70), (900, 300), (16_000, 9_000), (16_000, 1)];
    (0..1_500).map(move |i| {
        let mut world = World::sea(1 + pick(11), 1 + pick(11), 0, 0);
        let (width, height) = (world.extent.width(), world.extent.height());
        let (levels, bowl) = (2 + pick(12), pick(3));
        let (sea, climate) = (pick(3) as i32, pick(6));
        for at in 0..world.bed.len() {
            let (x, y) = (at as u32 % width, at as u32 / width);
            let inland = x.min(y).min(width - 1 - x).min(height - 1 - y);
            world.bed[at] = (pick(levels) + bowl * (5 - inland)) as i32 - sea;
            let mixed = if climate == 5 { pick(5) } else { climate };
            let (wet, dry) = climates[mixed as usize];
            world.rain[at] = wet * (1 + pick(4) as u16);
            world.evaporation[at] = dry * (997 + 3 * pick(3));
        }
        world.physics = SolvePhysics::for_recipe(8 + i % 2);
        world
    })
}

#[test]
fn every_stage_is_pinned() {
    let names = ["routes", "basins", "lakes", "flow", "reaches"];
    let mut all = names.map(|name| (name.to_owned(), vec![]));
    for world in random_worlds() {
        let mut c = Chain::new(&world, Caps::ample());
        // The ceilings a generation declares are enough for any world.
        c.caps.ocean = ocean::Limits::for_extent(world.extent);
        c.caps.routing = routing::Limits::for_extent(world.extent);
        if let Some(e) = STAGES.iter().find_map(|(_, run)| run(&mut c).err()) {
            // Three basins whose passes are as high as the exit can be left
            // spilling into each other (a few of these worlds).
            assert!(cause(&*e).ends_with("root destination cycle"));
            continue;
        }
        c.audit();
        for ((_, all), bytes) in all.iter_mut().zip(c.outputs()) {
            all.extend(bytes);
        }
    }
    golden::check("hydrology", all);
}

/// Drawn maps with what the water does on them. Rain is in millimetres a year,
/// evaporation in micrometres a month: 100 and 5000 give a cell 1 000 000 l,
/// half of which runs off, and cost 100 000 l more where a lake covers it.
const DRAWN: &str = "\
a bowl fills to its rim and spills into the sea: rain 100, evaporation 5000
20 20 20 20 20 20 20 20 20 0
20 11  1  5  2 10  3 11 12 0
20 20 20 20 20 20 20 20 20 0
lake 2,1: 7 cells to 12, 410000 l, spills 11300000
sea 12800000, outside 0, shallows 0

an arid bowl stops at the shelf it cannot pay for: rain 100, evaporation 20000
20 20 20 20 20 20 20 20 20 0
20 11  1  5  2 10  3 11 12 0
20 20 20 20 20 20 20 20 20 0
lake 2,1: 5 cells to 11, 340000 l, spills 0
sea 1500000, outside 0, shallows 2500000

120 litres short of a wet pit: rain 120, evaporation 50001
9 9 9
9 0 9
9 9 9
sea 0, outside 0, shallows 5400000

a pit exactly paid for is a millimetre deep: rain 120, evaporation 50000
9 9 9
9 0 9
9 9 9
lake 1,1: 1 cells to 1, 10000 l, spills 0
sea 0, outside 0, shallows 0

two lakes as high as the exit stay two: rain 100, evaporation 5000
9 9 9 9 9
9 0 5 1 5
9 9 9 9 9
lake 1,1: 1 cells to 5, 50000 l, spills 4400000
lake 3,1: 1 cells to 5, 40000 l, spills 7300000
sea 0, outside 7300000, shallows 0

a hollow below the sea is a lake: rain 100, evaporation 5000
9  9 9 0
9 -5 9 0
9  9 9 0
lake 1,1: 1 cells to 9, 140000 l, spills 4400000
sea 0, outside 4400000, shallows 0";

/// Retells every drawn world: where a lake lies, its cells, surface, volume and
/// yearly spill, then the exports and what evaporates from unpaid shelves.
#[test]
fn drawn_worlds() {
    for block in DRAWN.split("\n\n") {
        let (title, rest) = block.split_once('\n').unwrap();
        let (_, climate) = title.split_once(": rain ").unwrap();
        let (rain, evaporation) = climate.split_once(", evaporation ").unwrap();
        let end = rest.find(char::is_alphabetic).unwrap();
        let map = &rest[..end];
        let c = World::draw(map, rain.parse().unwrap(), evaporation.parse().unwrap()).solve();
        c.audit();
        let mut told = format!("{title}\n{map}");
        for (lake, water) in c.lakes.iter().zip(&c.annual.lakes) {
            let basin = c.basins.iter().find(|b| b.id == lake.basin).unwrap();
            let GlobalCell { x, y } = basin.anchor;
            let (cells, surface) = (lake.submerged_cells, lake.surface.raw());
            let (volume, spill) = (water.geometric_volume.0, lake.annual_outflow.0);
            told += &format!("lake {x},{y}: {cells} cells to {surface}, ");
            told += &format!("{volume} l, spills {spill}\n");
        }
        let (b, shallows) = (c.balance, c.balance.marginal_evaporation.0);
        let (sea, outside) = (b.sea_outflow.0, b.domain_outflow.0);
        told += &format!("sea {sea}, outside {outside}, shallows {shallows}");
        assert_eq!(told, block);
    }
}

/// Review 3.2-13: across a flat, equal distances went to the lowest index, so
/// flow ran in long parallel lines; recipe 9 breaks the ties by a hash.
#[test]
fn recipe_9_flat_ties_do_not_run_straight() {
    let mut flat = World::sea(41, 41, 0, 0);
    for (i, bed) in flat.bed.iter_mut().enumerate() {
        *bed = match (i % 41, i / 41) {
            (40, 20) => 9,
            (0 | 40, _) | (_, 0 | 40) => 20,
            _ => 10,
        };
    }
    let extent = flat.extent;
    let mut straightest = |hashed| {
        flat.physics.hashed_flat_ties = hashed;
        let records = flat.before("saddles").routing.records;
        let mut best = 0;
        for start in extent.indices() {
            let (mut at, mut run, mut last) = (start, 0, 0);
            while let Some(Receiver::Cell(next)) = records[at.raw() as usize].receiver(extent, at) {
                let step = next.raw().wrapping_sub(at.raw());
                run = if last == step { run + 1 } else { 1 };
                (at, last, best) = (next, step, best.max(run));
            }
            assert_eq!(at, cell(20 * 41 + 40), "the one outlet");
        }
        best
    };
    assert_eq!((straightest(false), straightest(true)), (30, 19));
}

/// Cutting either store at any call of any stage gives the failure back.
#[test]
fn every_failed_store_call_is_reported() {
    let mut chain = World::draw("9 9 9 9\n9 1 8 0\n9 9 9 9", 40_000, 9).before("sea");
    for (stage, run) in STAGES {
        for store in 0..2 {
            for calls in 0.. {
                let mut c = chain.clone();
                *[&mut c.routing.fuse, &mut c.flow.fuse][store] = calls;
                let Err(e) = run(&mut c) else { break };
                assert_eq!(cause(&*e), "cut", "{stage} at call {calls}");
            }
        }
        run(&mut chain).unwrap();
    }
}
