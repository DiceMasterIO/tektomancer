use super::*;
use crate::golden;
use crate::orchestrator::tests::fixtures::{random, refusal};

fn uneven(cells: usize, low: i32, spread: u32) -> Vec<i32> {
    let mut random = random();
    let height = |_| low.wrapping_add_unsigned(random(spread));
    (0..cells).map(height).collect()
}

/// The sea and the rim of the world stay as they are, and land stays land.
#[test]
fn evolved_terrain_is_pinned() {
    let mut cases = Vec::new();
    for (width, height, low, spread) in [
        (41, 31, -30_000, 300_000),
        (31, 31, -300_000, 900_000),
        (33, 47, 1, 3_000_000),
        (7, 5, i32::MAX - 9, 10),
    ] {
        let mut before = uneven(width * height, low, spread);
        before.iter_mut().step_by(11).for_each(|h| *h = 0);
        let uplift: Vec<_> = before.iter().rev().map(|h| h / 2).collect();
        let mut after = before.clone();
        evolve(&mut after, &uplift, width, height).unwrap();
        let grid = Grid::checked(width, height).unwrap();
        for (i, (&before, &after)) in before.iter().zip(&after).enumerate() {
            let fixed = before <= 0 || grid.boundary(i);
            assert!(if fixed { after == before } else { after > 0 });
        }
        let bytes = after.iter().flat_map(|h| h.to_le_bytes());
        cases.push((format!("{width} x {height}"), bytes.collect()));
    }
    golden::check("area_evolution", cases);
}

/// Backward Euler takes `c × drop / (1 + c)`, with `c` a hundredth of the
/// square root of the catchment in cells, and less down a diagonal.
#[test]
fn incision_follows_the_stream_power_law() {
    for (quarter_cells, drop, diagonal, removed) in [
        (400, 11_000, false, 1_000),
        (40_000, 9_000, false, 4_500),
        (4_000_000, 11_000, false, 10_000),
        (400, 15_140, true, 1_000),
        (9, 20_300, false, 300),
        (400, 50, false, 4),
        (400, -100, false, 0),
    ] {
        let area = mfd::ONE / 4 * quarter_cells;
        assert_eq!(implicit_incision(area, drop, diagonal), removed);
    }
    // It never takes a whole step away, whatever drains through.
    assert_eq!(implicit_incision(u64::MAX, 1, false), 0);
}

/// The edges of 512-cell areas do not show, erosion keeps the basins it finds
/// and does not dig new ones (logic/02).
#[test]
fn evolution_knows_no_areas_and_keeps_basins() {
    let plain = |height: i32| vec![height; 640 * 9];
    let mut plateau = plain(100_000);
    evolve_steps(&mut plateau, &plain(1), 640, 9, 5).unwrap();
    let row = &plateau[4 * 640 + 40..4 * 640 + 600];
    assert!(row[0] > 100_000 && row.iter().all(|h| *h == row[0]));

    let mut bowl = vec![100_000; 41 * 31];
    for y in 8..23 {
        bowl[y * 41 + 12..y * 41 + 29].fill(30_000);
    }
    evolve(&mut bowl, &vec![0; 41 * 31], 41, 31).unwrap();
    assert!((30_000..100_000).contains(&bowl[15 * 41 + 20]));

    // A valley that falls 1 m a cell, and only 5 cm from x = 513 on: there
    // the bed rises while the cell above it is cut.
    let cell = |i: usize| {
        let (x, side) = ((i % 520) as i32, (i / 520).abs_diff(32) as i32);
        1_000_000 - x.min(513) * 1_000 - (x - 513).max(0) * 50 + side * 10_000
    };
    let mut valley: Vec<_> = (0..520 * 65).map(cell).collect();
    evolve_steps(&mut valley, &vec![0; 520 * 65], 520, 65, 1).unwrap();
    assert!(valley[32 * 520 + 512] > valley[32 * 520 + 513]);
}

#[test]
fn a_rectangle_is_admitted_before_it_evolves() {
    let ground = vec![100; 6];
    for (width, height) in [(1, 6), (6, 1), (3, 3), (usize::MAX, 2), (1 << 16, 1 << 16)] {
        let mut terrain = ground.clone();
        refusal(evolve(&mut terrain, &ground, width, height));
        assert_eq!(terrain, ground);
    }
    refusal(evolve(&mut ground.clone(), &ground[1..], 3, 2));
    // 160 steps of 184 + 8 × 9 units and eight for each of 19 heap levels.
    let units = 640 * 640 * (640 + 160 * (184 + 72 + 8 * 19));
    assert_eq!(work_operations(640, 640).unwrap(), units);
    // Every buffer is reserved, and none grows.
    let grid = Grid::checked(13, 9).unwrap();
    let mut s = Scratch::new(grid).unwrap();
    s.flood(&uneven(grid.count, i32::MIN, u32::MAX), grid, 1);
    let wide = s.routing.capacity() + s.area.capacity() + 2 * s.queue.capacity();
    let narrow = s.next.capacity() + s.physical.capacity() + s.order.capacity();
    let lists = s.link.capacity() + s.head.capacity() + s.tail.capacity();
    let bytes = 8 * wide + 4 * (narrow + lists) + s.seen.capacity() + size_of::<Scratch>();
    assert_eq!(scratch_bytes(13, 9).unwrap(), bytes as u128);
}

/// Flat ground drains to every cell of the rim, each at its own height.
#[test]
fn the_whole_rim_is_an_outlet() {
    let grid = Grid::checked(13, 9).unwrap();
    let mut s = Scratch::new(grid).unwrap();
    s.flood(&[7; 13 * 9], grid, 1);
    assert!((0..grid.count).all(|i| grid.boundary(i) == (s.routing[i] == 7)));
}
