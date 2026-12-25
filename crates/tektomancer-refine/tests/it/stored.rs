//! Worlds read from disk (`WorldSource`), refusals and time budgets.

use crate::{gate::gate, golden, pinned::bytes, temp::Temp, world};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use tektomancer::World;
use tektomancer_refine::coastwet::measure;
use tektomancer_refine::{refine_block, refine_window, synthetic, CellKey, RefineError};
use tektomancer_refine::{WorldSource, MAX_WINDOW};

/// River, estuary, sea shore, lake, mountain, forest, town and the last row of
/// MICRO 42.
const CELLS: [(i64, i64); 8] = [
    (539, 842),
    (465, 953),
    (427, 1_238),
    (871, 1_387),
    (1_016, 912),
    (530, 810),
    (546, 658),
    (0, 2_047),
];

/// Blocks of a generated world, in any order, through any cache and from a
/// second source that shares the layers of the first.
#[test]
fn a_generated_world_is_pinned_in_any_order() {
    let world = World::load(world::plain()).unwrap();
    let src = WorldSource::new(&world).unwrap();
    let block = |src: &WorldSource, (x, y): (i64, i64)| {
        bytes(&refine_block(src, CellKey::new(x, y)).unwrap())
    };
    let forward = CELLS.map(|c| block(&src, c));
    let sibling = src
        .sibling(Arc::new(World::load(world::plain()).unwrap()))
        .unwrap();
    refine_window(&sibling, 464 * 64, 952 * 64, 128, 128).unwrap();
    let backward = CELLS.iter().rev().map(|&c| block(&sibling, c));
    assert!(backward.eq(forward.iter().rev().cloned()));
    let name = |(x, y)| format!("{x},{y}");
    golden::check("generated", CELLS.map(name).into_iter().zip(forward));
}

/// Of logic/09 §biome-calibration: no sand under a cliff, whose strip is two
/// cells at most, and hardly a pool outside the marshes.
#[test]
fn cliffs_have_no_beach_and_dry_land_no_pools() {
    let world = World::load(world::plain()).unwrap();
    let report = measure(&WorldSource::new(&world).unwrap(), 16).unwrap();
    let cliff = &report.strip["cliff"];
    let narrow: u64 = cliff.width_hist[..3].iter().sum();
    let few = narrow * 5 >= cliff.cells * 4 && cliff.cells > 100;
    assert!(few, "{cliff:?}");
    let pools = report.groups["all"].pools.pool_area_pct_outside_marsh;
    assert!(cliff.sand_ground_pct == 0.0 && pools < 1.0, "{pools}");
    let report = serde_json::to_vec(&report).unwrap();
    golden::check("generated_statistics", [("stride 16".into(), report)]);
}

/// A layer that cannot be read is an error, and the source works once it can.
/// Only the same world lends another source its layers.
#[test]
fn a_failed_read_leaves_the_source_usable() {
    let (dir, whole) = (Temp::new(), World::load(world::plain()).unwrap());
    let mut manifest = whole.manifest().clone();
    (manifest.seed, manifest.fine_terrain) = (1, None);
    tektomancer_core::write_manifest(&dir, &manifest).unwrap();
    let world = Arc::new(World::load(&dir).unwrap());
    let src = WorldSource::new(&world).unwrap();
    let block = || refine_block(&src, CellKey::new(300, 300));
    assert!(matches!(block(), Err(RefineError::Load(_))));
    std::fs::create_dir_all(dir.join("areas/00_00")).unwrap();
    for file in ["cells.bin", "objects.bin", "water.bin"] {
        let path = Path::new("areas/00_00").join(file);
        std::fs::copy(world::plain().join(&path), dir.join(&path)).unwrap();
    }
    block().unwrap();
    let whole = WorldSource::new(&whole).unwrap();
    let stranger = whole.sibling(Arc::clone(&world));
    assert!(matches!(stranger, Err(RefineError::NotSibling(_))));
}

#[test]
fn cells_and_windows_outside_the_world_are_refused() {
    let src = synthetic::world(42);
    for (x, y) in [(-1, 0), (0, -1), (16, 0), (0, 16)] {
        let refused = refine_block(&src, CellKey::new(x, y)).unwrap_err();
        let expected = matches!(refused, RefineError::OutOfWorld { what: "cell", .. });
        assert!(expected, "{x},{y}: {refused}");
    }
    for (x, y) in [(-1, 0), (0, -1), (1017, 0), (0, 1017)] {
        let refused = refine_window(&src, x, y, 8, 8).unwrap_err();
        let expected = matches!(refused, RefineError::OutOfWorld { what: "window", .. });
        assert!(expected, "{x},{y}: {refused}");
    }
    for (w, h) in [(0, 8), (8, 0), (MAX_WINDOW + 1, 8), (8, MAX_WINDOW + 1)] {
        let refused = refine_window(&src, 0, 0, w, h).unwrap_err();
        assert!(matches!(refused, RefineError::Window { .. }), "{w}x{h}");
    }
    let last = refine_window(&src, 1016, 1016, 8, 8).unwrap();
    assert_eq!(last.layout.squares.len(), 64);
}

/// `tektomancer-refine render` writes what the library makes; a bad cell exits 1.
#[test]
fn the_program_writes_the_librarys_map() {
    let dir = Temp::new();
    let run = |cell: &str| {
        let mut program = Command::new(env!("CARGO_BIN_EXE_tektomancer-refine"));
        program
            .args(["render", "--json", "--cell", cell, "--out"])
            .arg(dir.join("a.png"));
        program.arg("--world").arg(world::plain()).output().unwrap()
    };
    let refused = run("5000,0");
    assert_eq!(refused.status.code(), Some(1));
    let said = String::from_utf8(refused.stderr).unwrap();
    assert!(said.contains("outside the world"), "{said}");
    assert!(run("530,810").status.success());
    let world = World::load(world::plain()).unwrap();
    let src = WorldSource::new(&world).unwrap();
    let map = refine_window(&src, 530 * 64, 810 * 64, 64, 64).unwrap();
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    let written = ["a.layout.json", "a.rules.json", "a.meta.json"].map(read);
    let expected = [map.layout_json(), map.rules_json(), map.meta_json()].map(Result::unwrap);
    assert!(written == expected && dir.join("a.png").exists());
}

#[test]
#[ignore = "release gate"]
fn gate_refine_block() {
    let src = synthetic::world(42);
    gate("refine_block", 250, || {
        refine_block(&src, synthetic::FOREST_CELL).unwrap()
    });
}

#[test]
#[ignore = "release gate"]
fn gate_refine_quarter_block() {
    let src = synthetic::world(42);
    let CellKey { x, y } = synthetic::RIVER_CELL;
    let quarter = || refine_window(&src, x * 64 + 16, y * 64 + 16, 32, 32).unwrap();
    gate("refine_quarter_block", 100, quarter);
}
