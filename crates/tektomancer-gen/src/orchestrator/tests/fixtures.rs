//! What the tests of the orchestrator and its stores share.

use crate::hydrology::prepared_domain::PreparedDomain;
use crate::hydrology::types::PreparedTerrain;
use crate::orchestrator::prepared_files::{self, Limits, PreparedReader, PreparedWriter};
use std::{fs::File, io::BufWriter, path::Path};
use tektomancer_core::{GenerateConfig, HeightMm, LatitudeBand, RainfallMm, SizeKm};
use tektomancer_core::{TerrainFileWriter, TerrainPoint};

/// A change to sound input, and how its refusal reads.
pub(crate) type Bad<T> = (fn(&mut T), &'static str);

/// Why `result` is a refusal.
pub(crate) fn refusal<T>(result: Result<T, impl ToString>) -> String {
    match result {
        Ok(_) => panic!("nothing was refused"),
        Err(error) => error.to_string(),
    }
}

/// Copies of `intact`, one bit flipped in each, in the bytes `at` in turn.
pub(crate) fn flipped<'a>(
    intact: &'a [u8],
    at: impl Iterator<Item = usize> + 'a,
) -> impl Iterator<Item = Vec<u8>> + 'a {
    at.map(|at| {
        let mut bytes = intact.to_vec();
        bytes[at] ^= 1;
        bytes
    })
}

/// Repeatable numbers, each below the bound it is asked for.
pub(crate) fn random() -> impl FnMut(u32) -> u32 {
    let mut state = 1_u64;
    move |bound| {
        state = state.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(1);
        u32::try_from((state >> 32) % u64::from(bound)).unwrap()
    }
}

pub(crate) fn world(width_km: u32, height_km: u32) -> GenerateConfig {
    let (size, band) = (SizeKm::new(width_km, height_km), LatitudeBand::new(35, 55));
    GenerateConfig::new(size, band, 15).unwrap()
}

/// The smallest supported world: 640 × 640 cells in four tiles, of which the
/// first is exported.
pub(crate) fn smallest() -> PreparedDomain {
    PreparedDomain::for_config(world(64, 64)).unwrap()
}

/// Height, rain and temperature reference of a cell.
pub(crate) type Cell = (i32, u16, i32);

pub(crate) fn tile(ordinal: u32, cell: impl Fn(u32, u32) -> Cell) -> PreparedTerrain {
    let entry = smallest().entry(ordinal).unwrap();
    let (x0, y0) = (512 * (ordinal % 2), 512 * (ordinal / 2));
    let cells = (0..512 * 512).map(|i| cell(x0 + i % 512, y0 + i / 512));
    let cells: Vec<Cell> = cells.collect();
    PreparedTerrain {
        area: entry.area,
        valid: entry.valid,
        heights: cells.iter().map(|c| HeightMm::new(c.0)).collect(),
        annual_rain: cells.iter().map(|c| RainfallMm::new(c.1)).collect(),
        temperature_base_centi: cells.iter().map(|c| c.2).collect(),
    }
}

pub(crate) fn tile_limits(directory: &Path, cache_tiles: u32) -> Limits {
    Limits {
        ram_bytes: prepared_files::ram_required(directory, smallest(), cache_tiles).unwrap(),
        scratch_bytes: prepared_files::scratch_required(smallest()),
        cache_tiles,
        io_bytes: 1 << 40,
        io_operations: 1 << 20,
        tile_queries: 1 << 22,
    }
}

/// The prepared tiles of the smallest world, finished out of order.
pub(crate) fn tiles(
    directory: &Path,
    limits: Limits,
    cell: impl Fn(u32, u32) -> Cell,
) -> PreparedReader {
    let mut writer = PreparedWriter::new(directory, smallest(), limits).unwrap();
    for ordinal in [2, 0, 3, 1] {
        writer.write(&tile(ordinal, &cell)).unwrap();
    }
    writer.finish().unwrap()
}

/// Writes a terrain file of `nodes` (width and height).
pub(crate) fn terrain(
    path: &Path,
    [x_um, y_um]: [i64; 2],
    spacing_um: u32,
    [width, rows]: [u32; 2],
    height: impl Fn(u32, u32) -> i32,
) {
    let (origin, file) = (TerrainPoint { x_um, y_um }, File::create(path).unwrap());
    let file = BufWriter::new(file);
    let mut writer = TerrainFileWriter::new(file, origin, spacing_um, width, rows).unwrap();
    for y in 0..rows {
        let row = (0..width).map(|x| HeightMm::new(height(x, y)));
        writer.write_row(&row.collect::<Vec<_>>()).unwrap();
    }
    writer.finish().unwrap();
}
