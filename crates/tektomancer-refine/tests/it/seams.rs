//! Blocks join (logic/09 Invariants 2 and 3): each is drawn alone, from world
//! data only, and still agrees with everything beside it.

use crate::{cells, samples, seeded, Sample, MID};
use std::collections::BTreeSet;
use tektomancer_core::HeightMm;
use tektomancer_refine::block::depth_ft;
use tektomancer_refine::context::Ctx;
use tektomancer_refine::heights::Heights;
use tektomancer_refine::output::square_rules;
use tektomancer_refine::region::{RiverStyle, WaterRegion};
use tektomancer_refine::terrain::Phys;
use tektomancer_refine::trails::{edge_way, trails, Way};
use tektomancer_refine::water::{cell_channels, RiverWater};
use tektomancer_refine::{refine_window, Block, CellKey, GridSource};

/// Elevation and water depth of local square `(x, y)`.
fn level(b: &Block, (x, y): (i64, i64)) -> (i16, u8) {
    let i = usize::try_from(y * 64 + x).unwrap();
    (b.elevation_ft[i], b.depth_ft[i])
}

/// What a block computed for the ring around it is what its neighbour drew,
/// they share the corners of their edge, and deep water runs on across it
/// (review 3.4-3).
#[test]
fn neighbours_agree_along_their_edge() {
    let mut pairs = 0;
    for (a, b) in samples().iter().flat_map(neighbours) {
        let east = b.cell.x > a.cell.x;
        let turn = |(x, y): (i64, i64)| if east { (x, y) } else { (y, x) };
        for k in 0..64 {
            let (near, far) = (turn((63, k)), turn((0, k)));
            let ring = |of: &Block, beside: &Block, at: (i64, i64)| {
                let (gx, gy) = (beside.origin.0 + at.0, beside.origin.1 + at.1);
                *of.halo.get(gx, gy).unwrap()
            };
            let (last, first) = (level(a, near), level(b, far));
            let rings = (ring(b, a, near), ring(a, b, far));
            assert_eq!(rings, (last, first), "{:?} {k}", a.cell);
            let step = last.1.abs_diff(first.1);
            assert!(
                last.1.min(first.1) < 5 || step <= 3,
                "{:?} {k}: {step} ft",
                a.cell
            );
        }
        for k in 0..65 {
            let corner = |b: &Block, at| {
                let (x, y) = turn(at);
                b.corners[usize::try_from(y * 65 + x).unwrap()]
            };
            assert_eq!(corner(a, (64, k)), corner(b, (0, k)), "{:?} {k}", a.cell);
        }
        pairs += 1;
    }
    assert!(pairs > 60, "{pairs}");
}

/// Pairs of a sample's blocks, the second east or south of the first.
fn neighbours(sample: &Sample) -> impl Iterator<Item = (&Block, &Block)> {
    let blocks = || sample.blocks.iter();
    blocks().flat_map(move |a| {
        let next = [a.cell.offset(1, 0), a.cell.offset(0, 1)];
        blocks()
            .filter(move |b| next.contains(&b.cell))
            .map(move |b| (a, b))
    })
}

/// Cover and foliage at a block's edge count the trees of the next block.
#[test]
fn rules_at_the_edge_read_the_next_block() {
    let wood = cells(3).map(|(x, y)| samples()[0].block(x + 1, y + 1));
    let items: Vec<_> = wood.flat_map(|b| b.items.iter().cloned()).collect();
    let centre = samples()[0].block(2, 2);
    let rules = |items: &[_]| square_rules(centre, items, &BTreeSet::new());
    assert_eq!(rules(&items), centre.rules);
    assert_ne!(rules(&centre.items), centre.rules);
}

/// A window at any offset holds the squares, rules and items of its blocks.
#[test]
fn a_window_joins_its_blocks() {
    let (world, x0, y0) = (&samples()[0], 9 * 64 + 40, 6 * 64 + 50);
    let window = refine_window(&world.src, x0, y0, 70, 60).unwrap();
    assert_eq!(window.layout.name, "tektomancer-window-616-434-70x60");
    assert_eq!(window.layout.origin, Some([x0, y0]));
    let squares = window.layout.squares.iter().zip(&window.rules.squares);
    for (i, (sq, rule)) in (0..).zip(squares) {
        let (gx, gy) = (x0 + i % 70, y0 + i / 70);
        let (b, at) = (world.block(gx / 64, gy / 64), (gx % 64, gy % 64));
        let k = usize::try_from(at.1 * 64 + at.0).unwrap();
        assert_eq!((sq.elevation_ft, sq.water_depth_ft), level(b, at));
        assert_eq!((&*sq.ground, sq.dryness), (b.ground[k], b.dryness[k]));
        assert_eq!(*rule, b.rules[k].cell());
    }
    let near = |v: f64, from: i64, side: f64| (0.0..side).contains(&(v - from as f64));
    let blocks = [(9, 6), (10, 6), (9, 7), (10, 7)].map(|(x, y)| world.block(x, y));
    let items = blocks.into_iter().flat_map(|b| &b.items);
    let inside = items.filter(|i| near(i.x, x0, 70.0) && near(i.y, y0, 60.0));
    assert_eq!(inside.count(), window.layout.placements.len());
}

/// Height and water asked for point by point, as towns, fields, roads and
/// relief tiles do, are the block's own (logic/17 §water).
#[test]
fn point_queries_answer_as_the_blocks_do() {
    std::thread::scope(|threads| {
        for sample in samples() {
            threads.spawn(move || sample.blocks.iter().for_each(|b| query(&sample.src, b)));
        }
    });
}

fn query(src: &GridSource, b: &Block) {
    let ((x0, y0), mut heights) = (b.origin, Heights::new());
    let around = (x0, y0, x0 + 63, y0 + 63);
    let water = WaterRegion::gather(src, around, RiverStyle::default()).unwrap();
    let ring = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| b.cell.offset(dx, dy)));
    let channels = RiverWater::new(ring.flat_map(|c| cell_channels(src, c).unwrap()));
    for (x, y) in cells(64).step_by(7) {
        let (gx, gy) = (x0 + x, y0 + y);
        let (u, v) = (gx as f64 + 0.5, gy as f64 + 0.5);
        let (elevation, depth) = level(b, (x, y));
        let open = water.standing(u, v, false).is_some();
        assert_eq!(heights.elevation_ft(src, gx, gy).unwrap(), elevation);
        assert_eq!(heights.open_water(src, gx, gy).unwrap(), open);
        let river = water.river((u, v)).is_some_and(|bank| bank.d <= 0.0);
        assert_eq!(channels.is_water(gx, gy), river, "{gx},{gy}");
        let mut there = Phys::default();
        let Some(at) = water.standing(u, v, true) else {
            assert_eq!(river, depth > 0, "{gx},{gy}");
            continue;
        };
        (there.water, there.depth_m) = (at.kind, at.depth_m);
        assert_eq!(depth_ft(&there), depth, "{gx},{gy}");
    }
}

/// A block knows its neighbour's trails as the neighbour draws them, so
/// nothing grows on them at its edge, and a trail runs on across the edge. It
/// prefers a saddle, which is read from the cells around it (review 3.4-10).
#[test]
fn neighbours_see_the_same_trails() {
    let mut crossed = 0;
    for seed in 0..12 {
        let src = seeded(seed, |x, y, c| {
            let height = match (x, y) {
                (5, 3 | 5) => 190,
                (5, 4) => 150,
                (4 | 6, 4) => 115,
                _ => 100 + (x + y) % 3,
            };
            c.height = HeightMm::new(1_000 * i32::try_from(height).unwrap());
        });
        let [west, east] = [3, 4].map(|x| Ctx::gather(&src, CellKey::new(x, 4)).unwrap());
        let ways = [(1, 0), (0, 1)].map(|(x, y)| edge_way(&east, MID, MID.offset(x, y)));
        let [west, east] = [west, east].map(|ctx| trails(&ctx));
        for (x, y) in (0..64).flat_map(|y| (3 * 64..5 * 64).map(move |x| (x, 4 * 64 + y))) {
            assert_eq!(west.at(x, y), east.at(x, y), "seed {seed} at {x},{y}");
        }
        let at = |x: i64, y: i64| east.at(4 * 64 + x, 4 * 64 + y);
        let over_east = (0..64).any(|k| [at(63, k), at(64, k)] == [ways[0]; 2]);
        let over_south = (0..64).any(|k| [at(k, 63), at(k, 64)] == [ways[1]; 2]);
        assert!(over_east && over_south, "seed {seed}: {ways:?}");
        crossed += ways.iter().filter(|&&way| way != Way::None).count();
    }
    assert!((6..24).contains(&crossed), "{crossed}");
}
