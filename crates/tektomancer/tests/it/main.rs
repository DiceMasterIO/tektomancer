//! Saved worlds: loading them, and exporting images and JSON from them.
#![allow(clippy::unwrap_used)]

#[path = "../../../../tests/support/golden.rs"]
mod golden;
#[path = "../../../../tests/support/temp.rs"]
mod temp;

mod exports;
mod loading;

use std::path::{Path, PathBuf};
use tektomancer::{AreaCells, AreaObjects, Cell, GenerateConfig, LatitudeBand, Manifest, SizeKm};
use tektomancer::{TerrainKind, ValidationStats};
use tektomancer_core::hydrology::ChannelEdge;
use tektomancer_core::{AreaCoord, CellCoord, DischargeMilli, GlobalCell, HeightMm, AREA_CELLS};
use temp::Temp;

fn area_dir(world: &Path, x: i32, y: i32) -> PathBuf {
    world.join("areas").join(AreaCoord::new(x, y).dir_name())
}

fn write_objects(world: &Path, x: i32, y: i32, objects: &AreaObjects) {
    let bytes = tektomancer_core::encode_objects(objects).unwrap();
    std::fs::write(area_dir(world, x, y).join("objects.bin"), bytes).unwrap();
}

/// A saved legacy world of `wide` × `high` areas: land that rises to the
/// south-east, with a short channel in area 0,0.
fn saved(wide: i32, high: i32) -> Temp {
    let dir = Temp::new();
    let km = |areas| (u32::try_from(areas).unwrap() * 51).max(64);
    let size = SizeKm::new(km(wide), km(high));
    let manifest = Manifest {
        format_version: tektomancer_core::FORMAT_VERSION,
        arda_version: "0.1.0".into(),
        seed: 42,
        config: GenerateConfig::new(size, LatitudeBand::new(35, 55), 15).unwrap(),
        areas_wide: wide,
        areas_high: high,
        stats: ValidationStats {
            land_fraction_permille: 1_000,
            area_count: u32::try_from(wide * high).unwrap(),
            settlement_count: 0,
            named_river_count: 0,
            river_count: 0,
        },
        fine_terrain: None,
    };
    tektomancer_core::write_manifest(&dir, &manifest).unwrap();
    for (ax, ay) in (0..high).flat_map(|y| (0..wide).map(move |x| (x, y))) {
        let mut cells = AreaCells::flat(Cell::default());
        for (x, y) in (0..AREA_CELLS).flat_map(|y| (0..AREA_CELLS).map(move |x| (x, y))) {
            // The product tells diagonal neighbours apart.
            let (gx, gy) = (ax * 512 + i32::from(x), ay * 512 + i32::from(y));
            let cell = Cell {
                height: HeightMm::new(100_000 + gx * 17 + gy * 29 + gx * gy),
                terrain: TerrainKind::Land,
                ..Cell::default()
            };
            cells.set(CellCoord::new(x, y).unwrap(), cell);
        }
        std::fs::create_dir_all(area_dir(&dir, ax, ay)).unwrap();
        let path = area_dir(&dir, ax, ay).join("cells.bin");
        std::fs::write(path, tektomancer_core::encode_cells(&cells)).unwrap();
        write_objects(&dir, ax, ay, &AreaObjects::empty());
    }
    let mut objects = AreaObjects::empty();
    objects.channel_edges.push(ChannelEdge {
        from: GlobalCell { x: 20, y: 20 },
        to: GlobalCell { x: 21, y: 21 },
        from_width_dm: 10,
        to_width_dm: 20,
        discharge: DischargeMilli::new(1_000),
    });
    write_objects(&dir, 0, 0, &objects);
    dir
}
