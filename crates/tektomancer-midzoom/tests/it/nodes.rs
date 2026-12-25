//! Refined heights on a synthetic mountain and plain (logic/17 §detail,
//! §means, §pits and Invariants 1 to 5).

use crate::{gate::gate, golden};
use std::cmp::Reverse;
use tektomancer_core::{Cover, TerrainKind};
use tektomancer_midzoom::detail::{detail, Style};
use tektomancer_midzoom::fixed::organic_q12;
use tektomancer_midzoom::refine::MAX_NODES;
use tektomancer_midzoom::{refine_nodes, refine_nodes_for, refine_tile, CellInfo, GridTerrain};
use tektomancer_midzoom::{HeightTile, MidzoomError, FINE_UM};

/// Noise of about ±`mm` over 170 m.
fn bumps(x: i64, y: i64, mm: i64) -> i64 {
    (organic_q12(1, 2, x * FINE_UM, y * FINE_UM, 170_000_000) - 2_048) * mm / 1_024
}

fn height(mm: i64) -> i32 {
    i32::try_from(mm).unwrap()
}

/// A mountain of 2.6 km cut by eight valleys.
fn mountain() -> GridTerrain {
    GridTerrain::from_fn(42, 320, 320, |x, y| {
        let (dx, dy) = ((x - 160).abs(), (y - 160).abs());
        let (far, near) = (dx.max(dy), dx.min(dy));
        let beside = near.min(far - near);
        height(2_600_000 - 13_000 * far - 5_000 * near + 9_000 * beside + bumps(x, y, 8_000))
    })
}

/// A plain rising 2 % eastward out of the sea.
fn lowland() -> GridTerrain {
    GridTerrain::from_fn(3, 200, 200, |x, y| {
        height(781 * x - 40_000 + bumps(x, y, 2_000))
    })
}

#[test]
fn refined_heights() {
    let (peak, plain) = (mountain(), lowland());
    let rock = peak.cell;
    let on = |cover| CellInfo { cover, ..rock };
    let (mut river, mut lake) = (rock, rock);
    river.river_width_dm = 40;
    lake.terrain = TerrainKind::Lake;
    let cases = [
        ("rock 1", &peak, rock, 1, 0),
        ("rock 2", &peak, rock, 2, 0),
        ("rock 4", &peak, rock, 4, 0),
        ("rock 8", &peak, rock, 8, 0),
        ("coarse pixels", &peak, rock, 4, 50_000_000),
        ("scrub", &peak, on(Cover::Scrub), 4, 0),
        ("grass", &peak, on(Cover::Grass), 4, 0),
        ("forest", &peak, on(Cover::Forest), 4, 0),
        ("marsh", &peak, on(Cover::Marsh), 4, 0),
        ("river", &peak, river, 4, 0),
        ("lake", &peak, lake, 4, 0),
        ("lowland", &plain, rock, 4, 0),
        ("shore", &plain, lake, 4, 0),
    ];
    let cases = cases.map(|(name, world, cell, n, wave)| {
        let mut world = world.clone();
        world.cell = cell;
        let west = if world.wide == 320 { 170 } else { 30 };
        let tile = refine_nodes_for(&world, (west * n + 5, 150 * n - 3, 120, 90), n, wave);
        let heights = tile.unwrap().heights_mm;
        let bytes = heights.iter().flat_map(|h| h.to_le_bytes());
        (name.to_owned(), bytes.collect())
    });
    golden::check("nodes", cases);
}

/// A node has one height, whatever window asks for it.
#[test]
fn windows_join() {
    let world = mountain();
    for n in [2, 4] {
        let a = refine_nodes(&world, 160 * n + 37, 160 * n + 37, 96, 80, n).unwrap();
        let b = refine_nodes(&world, 160 * n + 87, 160 * n + 68, 90, 70, n).unwrap();
        let mut shared = 0;
        for (i, j) in (b.i0..a.i0 + 96).flat_map(|i| (b.j0..a.j0 + 80).map(move |j| (i, j))) {
            assert_eq!(a.node(i, j).unwrap(), b.node(i, j).unwrap(), "{i},{j}");
            shared += 1;
        }
        assert_eq!(shared, 46 * 49);
    }
}

/// The mean of the 39 m around a stored node stays its height, within 0.3 m
/// on average and 2.5 m at worst, though relief is added between.
#[test]
fn means_keep_the_stored_heights() {
    let world = mountain();
    let tile = refine_nodes(&world, 660, 560, 256, 256, 4).unwrap();
    let node = |i, j| i64::from(tile.node(i, j).unwrap());
    let (mut worst, mut sum, mut added, mut count) = (0, 0, 0, 0);
    for (x, y) in (167..227).flat_map(|x| (142..202).map(move |y| (x, y))) {
        let (i, j) = (4 * x, 4 * y);
        let share = |d: i64| if d.abs() == 2 { 1 } else { 2 };
        let around = (-2..=2).flat_map(|dx| (-2..=2).map(move |dy| (dx, dy)));
        let shares = around.map(|(dx, dy)| share(dx) * share(dy) * node(i + dx, j + dy));
        let stored = world.heights[usize::try_from(y * world.wide + x).unwrap()];
        let off = (shares.sum::<i64>() / 64 - i64::from(stored)).abs();
        (worst, sum, count) = (off.max(worst), sum + off, count + 1);
        added += (node(i + 2, j + 2) - (node(i, j) + node(i + 4, j + 4)) / 2).abs();
    }
    let (mean, added) = (sum / count, added / count);
    assert!(worst <= 2_500 && mean < 300, "{worst} mm, {mean} mm");
    assert!(added > 400, "{added} mm");
}

/// The nodes beside node `k` of a `side × side` grid, with their distance in
/// thousandths of the spacing.
fn beside(k: usize, side: usize) -> impl Iterator<Item = (usize, i64)> {
    let steps = (0..9).filter(|s| *s != 4).map(|s| (s % 3, s / 3));
    let (x, y) = (k % side, k / side);
    steps.filter_map(move |(dx, dy)| {
        let (nx, ny) = ((x + dx).checked_sub(1)?, (y + dy).checked_sub(1)?);
        let run = if dx == 1 || dy == 1 { 1_000 } else { 1_414 };
        (nx < side && ny < side).then_some((ny * side + nx, run))
    })
}

/// Nodes that drain at least `area` nodes by steepest descent.
fn channels(z: &[i64], side: usize, area: i64) -> Vec<(f64, f64)> {
    let mut order: Vec<usize> = (0..z.len()).collect();
    order.sort_by_key(|&k| Reverse((z[k], k)));
    let mut drained = vec![1; z.len()];
    for k in order {
        let down = beside(k, side).map(|(n, run)| ((z[k] - z[n]) * 1_000 / run, n));
        if let Some((_, n)) = down.max().filter(|(drop, _)| *drop > 0) {
            drained[n] += drained[k];
        }
    }
    let large = (0..z.len()).filter(|&k| drained[k] >= area);
    let at = |k| ((k % side) as f64, (k / side) as f64);
    large.map(at).collect()
}

fn heights(tile: &HeightTile) -> Vec<i64> {
    tile.heights_mm.iter().map(|&h| h.into()).collect()
}

/// Refined channels of 0.3 km² and more run within 60 m of the stored ones,
/// and no hollow is deeper than half a metre.
#[test]
fn water_still_runs_off_as_stored() {
    let (world, side) = (mountain(), 320);
    let tile = refine_nodes(&world, 4 * 172, 4 * 130, side, side, 4).unwrap();
    let refined = heights(&tile);
    // Each node fills to the lowest rim on any way out.
    let ends = [0, side - 1];
    let rim = |k: usize| ends.contains(&(k % side)) || ends.contains(&(k / side));
    let start = |k| if rim(k) { refined[k] } else { i64::MAX };
    let mut level: Vec<i64> = (0..refined.len()).map(start).collect();
    let mut settled = false;
    while !settled {
        settled = true;
        for k in (0..refined.len()).chain((0..refined.len()).rev()) {
            let way = beside(k, side).map(|(n, _)| level[n]).min().unwrap();
            let fill = way.max(refined[k]);
            if fill < level[k] {
                (level[k], settled) = (fill, false);
            }
        }
    }
    assert!(level.iter().zip(&refined).all(|(l, z)| l - z <= 500));
    let stored = |k: usize| i64::from(world.heights[(k / 80 + 130) * 320 + k % 80 + 172]);
    let stored: Vec<_> = (0..80 * 80).map(stored).collect();
    let trunks = channels(&stored, 80, 65);
    let streams = channels(&refined, side, 3_146);
    let near = streams.iter().filter(|(x, y)| {
        let off = |(u, v): &(f64, f64)| (u * 4.0 - x).hypot(v * 4.0 - y) * 9.765_625;
        trunks.iter().any(|t| off(t) < 60.0)
    });
    let (near, all) = (near.count(), streams.len());
    assert!(all > 200 && near * 10 >= all * 9, "{near} of {all}");
}

/// Detail is as strong on slopes of every bearing, and gentle low ground
/// gets no ribs or gullies.
#[test]
fn detail_follows_the_slope_not_the_grid() {
    let (step, min_wave_um, rib_q12) = (FINE_UM / 4, 0, 0);
    let style = Style {
        min_wave_um,
        rib_q12,
    };
    let energy = (0..12).map(|k| {
        let (sin, cos) = (f64::from(k) * 15.0).to_radians().sin_cos();
        #[allow(clippy::cast_possible_truncation)]
        let slope = ((cos * 2_048.0) as i64, (sin * 2_048.0) as i64);
        let at = (0..120).flat_map(|i| (0..120).map(move |j| (3_000_000_000 + i * step, j * step)));
        let detail = at.map(|(x, y)| detail(7, x, y, step, slope, 4_000, style).gradient_q12);
        let energy = detail.map(|(gx, gy)| (gx * gx + gy * gy) / 1_000);
        energy.sum::<i64>()
    });
    let energy: Vec<_> = energy.collect();
    let (least, most) = (energy.iter().min().unwrap(), energy.iter().max().unwrap());
    assert!(*least > 0 && most * 100 <= least * 110, "{energy:?}");
    let plain = refine_nodes(&lowland(), 480, 300, 160, 160, 4).unwrap();
    let z = heights(&plain);
    let bend = |k: usize| z[k - 1] + z[k + 1] + z[k - 160] + z[k + 160] - 4 * z[k];
    let inner = (160..159 * 160).filter(|k| k % 160 % 159 != 0);
    let worst = inner.map(|k| bend(k).abs()).max().unwrap();
    assert!(worst < 250, "{worst} mm a node²");
}

#[test]
fn windows_and_spacings_are_limited() {
    let world = lowland();
    let most = MAX_NODES;
    for (w, h, n) in [
        (0, 8, 4),
        (8, 0, 4),
        (most + 1, 8, 4),
        (8, most + 1, 4),
        (8, 8, 3),
    ] {
        let refused = refine_nodes(&world, 0, 0, w, h, n).unwrap_err();
        assert!(matches!(refused, MidzoomError::Window(_)), "{w}x{h} by {n}");
    }
    let tile = |size, spacing| refine_tile(&world, 1_000.0, 2_000.0, size, spacing);
    for (size, spacing) in [(0.0, 9.0), (90.0, 0.0), (90.0, f64::NAN)] {
        assert!(matches!(tile(size, spacing), Err(MidzoomError::Window(_))));
    }
    // The spacing snaps to 39.0625 m halved up to three times.
    let snapped = [90.0, 19.0, 9.7, 4.0, 0.1].map(|spacing| tile(300.0, spacing).unwrap().n);
    assert_eq!(snapped, [1, 2, 4, 8, 8]);
    let whole = tile(300.0, 9.7).unwrap();
    let sample = |i, j| whole.sample(i * FINE_UM / 4, j * FINE_UM / 4);
    let height = sample(100, 202).map(|p| p.height_mm);
    assert_eq!(height, whole.node(100, 202).map(i64::from));
    assert!(sample(97, 202).is_none() && whole.node(129, 202).is_none());
    let shape = [whole.width, whole.height];
    assert_eq!((whole.i0, whole.j0, shape), (97, 199, [32, 33]));
}

#[test]
#[ignore = "release gate"]
fn gate_midzoom_refine_nodes() {
    let world = mountain();
    let tile = || refine_nodes(&world, 512, 512, 270, 270, 4).unwrap();
    gate("midzoom_refine_nodes", 150, tile);
}
