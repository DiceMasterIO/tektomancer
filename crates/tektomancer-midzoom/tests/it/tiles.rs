//! Relief tiles, and what they share with the battle maps (logic/17 §render,
//! §water, §labels and Invariants 6, 9 and 10).

use crate::{corner, gate::gate, golden, plain, settled, society, temp::Temp, PYRAMID};
use std::sync::Arc;
use tektomancer::World;
use tektomancer_midzoom::labels::{draw_tile, draw_window, labeler};
use tektomancer_midzoom::{refine_tile, render_tile, render_window, water_mask, world_lattice};
use tektomancer_midzoom::{MidzoomError, ReliefWorld, Rgba};
use tektomancer_refine::{refine, CellKey, Source};
use tektomancer_settle::output::read_json;

/// The tile at level `z` that holds world metres `(x, y)`.
fn tile(relief: &ReliefWorld, z: u32, (x, y): (i64, i64)) -> Rgba {
    let at = |m: i64| u32::try_from(m * 1_000_000 / PYRAMID.pixel_um(z) / 256).unwrap();
    render_tile(relief, &PYRAMID, z, at(x), at(y)).unwrap()
}

#[test]
fn tiles() {
    let (mountain, river, lake) = ((86_450, 92_850), (53_950, 84_250), (87_100, 138_700));
    let (harbour, village, fields) = ((46_250, 94_550), (50_950, 86_750), (59_050, 89_350));
    let (bare, worked) = (plain(), &settled().relief);
    let cases = [
        ("mountain", bare, 6, mountain),
        ("coast", bare, 7, harbour),
        ("river", bare, 9, river),
        ("lake", bare, 10, lake),
        ("worked mountain", worked, 5, mountain),
        ("harbour", worked, 7, harbour),
        ("harbour", worked, 10, harbour),
        ("village", worked, 6, village),
        ("village", worked, 9, village),
        ("village", worked, 11, village),
        ("fields", worked, 8, fields),
        ("orchard", worked, 10, (61_550, 62_950)),
        ("meadow", worked, 6, (50_350, 66_850)),
    ];
    let images = std::thread::scope(|threads| {
        let draw = cases.map(|(_, relief, z, at)| threads.spawn(move || tile(relief, z, at)));
        draw.map(|image| image.join().unwrap().pixels)
    });
    let names = cases.map(|(name, _, z, _)| format!("{name} {z}"));
    golden::check("tiles", names.into_iter().zip(images));
}

/// Tiles are cut from one picture, worked land and names included, so
/// neighbours join to the pixel. Outside the world a pixel is transparent.
#[test]
fn tiles_join() {
    let dir = society::settled().join("society");
    let places = read_json(&dir.join("gazetteer.json")).unwrap();
    let towns = &settled().land.people().files.settlements.settlements;
    let names = labeler(&PYRAMID, &places, towns).unwrap();
    // The first two have a name across the edge; the third is the world's.
    for (z, x, y, crossed) in [(6, 14, 21, true), (9, 136, 164, true), (5, 15, 9, false)] {
        let origin = (i64::from(x) * 256, i64::from(y) * 256);
        let relief = &settled().relief;
        let mut whole = render_window(relief, &PYRAMID, z, origin, (512, 256)).unwrap();
        let bare = whole.pixels.clone();
        draw_window(&names, z, origin, &mut whole);
        let written = |k: usize| whole.pixels[4 * k..4 * k + 4] != bare[4 * k..4 * k + 4];
        let across = (0..256).any(|row| written(512 * row + 255) && written(512 * row + 256));
        assert_eq!(across, crossed, "{z}/{x}/{y}");
        let [west, east] = [x, x + 1].map(|x| {
            let mut tile = render_tile(relief, &PYRAMID, z, x, y).unwrap();
            draw_tile(&names, z, x, y, &mut tile);
            tile.pixels
        });
        for (k, row) in whole.pixels.chunks(2_048).enumerate() {
            let line = k * 1_024..(k + 1) * 1_024;
            assert!(row[..1_024] == west[line.clone()], "{z}/{x}/{y} row {k}");
            assert!(row[1_024..] == east[line], "{z}/{x}/{y} row {k}, east");
        }
        let shown = [west, east].map(|t| t.chunks(4).filter(|p| p[3] == 255).count());
        assert_eq!(shown, [65_536, if z == 5 { 0 } else { 65_536 }]);
    }
}

#[test]
fn tiles_off_the_pyramid_are_refused() {
    for (z, x, y) in [(4, 0, 0), (13, 0, 0), (6, 64, 0), (6, 0, 64)] {
        let refused = render_tile(plain(), &PYRAMID, z, x, y).unwrap_err();
        let expected = matches!(refused, MidzoomError::OutOfPyramid { .. });
        assert!(expected, "{z}/{x}/{y}: {refused}");
    }
    // A world of an old recipe has no fine terrain to refine.
    let dir = Temp::new();
    let mut manifest = plain().world().manifest().clone();
    manifest.fine_terrain = None;
    tektomancer_core::write_manifest(&dir, &manifest).unwrap();
    let old = ReliefWorld::new(Arc::new(World::load(&dir).unwrap()));
    assert!(matches!(old, Err(MidzoomError::NoFineTerrain)));
}

/// The world's colours at evenly spaced points, which tint a battle map.
#[test]
fn colour_lattices() {
    let at = (46_000_000_000, 94_300_000_000);
    let colours = |origin, step, size| world_lattice(plain(), origin, step, size);
    let edge = (102_300_000_000, 90_000_000_000);
    let cases = [("coast", at, 25_000_000), ("edge", edge, 40_000_000)];
    let cases = cases.map(|(name, origin, step)| {
        let found = colours(origin, step, (24, 16)).unwrap();
        let mut bytes = found.colours.concat();
        bytes.extend(found.land.iter().map(|&dry| u8::from(dry)));
        (name.to_owned(), bytes)
    });
    golden::check("lattices", cases);
    let metre = 1_000_000;
    for (step, size) in [(metre - 1, (4, 4)), (metre, (0, 4)), (metre, (4, 513))] {
        let refused = colours(at, step, size);
        assert!(matches!(refused, Err(MidzoomError::Window(_))));
    }
}

/// Land and water of a tile at a pixel per square are the battle map's,
/// square for square: rivers, an estuary, a lake and the sea.
#[test]
fn water_is_the_battle_maps() {
    for (x, y) in [(539, 842), (465, 953), (427, 1_238), (871, 1_387)] {
        let cell = refine(plain().water_source(), CellKey::new(x, y)).unwrap();
        let wet: Vec<bool> = cell.depth_ft.iter().map(|&d| d > 0).collect();
        let mask = water_mask(plain(), &PYRAMID, 9, corner((x, y)), (64, 64)).unwrap();
        assert!(mask == wet && wet.contains(&true), "cell {x},{y}");
    }
}

/// Over land cells across the world, relief and battle map stand within about
/// one of the map's 5-ft steps of each other, without bias, steep cells
/// within 3.5 m, and both are wooded where the world is.
#[test]
fn ground_is_the_battle_maps() {
    let src = plain().water_source();
    let cells = (0..21 * 16).map(|i| CellKey::new(64 * (i % 16) + 40, 96 * (i / 16) + 50));
    let land = cells.map(|k| (k, src.cell(k).unwrap()));
    let land = land.filter(|(_, c)| c.terrain == tektomancer::TerrainKind::Land);
    let (mut off, mut bias, mut wooded) = (Vec::new(), Vec::new(), Vec::new());
    for (k, cell) in land.step_by(4) {
        let block = refine(src, k).unwrap();
        let (x, y) = (k.x as f64 * 100.0, k.y as f64 * 100.0);
        let tile = refine_tile(plain().terrain(), x - 10.0, y - 10.0, 120.0, 1.5625).unwrap();
        let gap = |i: usize| {
            let square = [i % 64, i / 64].map(|v| i64::try_from(v).unwrap());
            let um = |cell: i64, s: i64| ((cell * 64 + s) * 2 + 1) * 781_250 - 50_000_000;
            let there = tile.sample(um(k.x, square[0]), um(k.y, square[1])).unwrap();
            there.height_mm as f64 / 1_000.0 - f64::from(block.elevation_ft[i]) * 0.3048
        };
        let dry: Vec<_> = (0..4_096)
            .filter(|&i| block.depth_ft[i] == 0)
            .map(gap)
            .collect();
        if !dry.is_empty() {
            let mean = |sum: f64| sum / dry.len() as f64;
            off.push(mean(dry.iter().map(|g| g.abs()).sum()));
            bias.push(mean(dry.iter().sum()));
            assert!(
                cell.slope_milli_deg < 30_000 || bias[bias.len() - 1] <= 3.5,
                "{k:?}"
            );
        }
        let floor = ["forest_floor", "leaf_litter", "moss"];
        let woods = block.ground.iter().filter(|g| floor.contains(g)).count();
        wooded.push((cell.cover == tektomancer::Cover::Forest) == (woods * 10 >= 4_096 * 3));
    }
    off.sort_by(f64::total_cmp);
    bias.sort_by(f64::total_cmp);
    let (middle, tenth) = (off.len() / 2, off.len() * 9 / 10);
    assert!(
        off.len() >= 20 && off[middle] <= 1.5 && off[tenth] <= 3.0,
        "{off:.1?}"
    );
    assert!(bias[middle].abs() <= 0.8, "{bias:.1?}");
    let same = wooded.iter().filter(|&&a| a).count();
    assert!(same * 10 >= wooded.len() * 8, "{same} of {}", wooded.len());
}

#[test]
#[ignore = "release gate"]
fn gate_midzoom_warm_tile_z7() {
    let mut x = 55;
    let next = || {
        x += 1;
        render_tile(plain(), &PYRAMID, 7, x, 95).unwrap()
    };
    gate("midzoom_warm_tile_z7", 150, next);
}
