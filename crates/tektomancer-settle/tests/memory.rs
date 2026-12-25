//! The stage admits a world at `BYTES_PER_CELL` bytes a cell and its peak
//! stays inside that. Its own process, so nothing else moves the high-water
//! mark.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use tektomancer_settle::grid::BYTES_PER_CELL;
use tektomancer_settle::{run, synthetic, PlaceParams};

#[path = "../../../tests/support/temp.rs"]
mod temp;

/// Bytes that do not grow with the world: allocator arenas, the harness and
/// embedded tables. The peak varies by a few MiB from run to run.
const FIXED_BYTES: u64 = 16 << 20;

/// The process's peak resident set, bytes.
fn peak_rss() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|l| l.starts_with("VmHWM:")).unwrap();
    let kb = line.split_whitespace().nth(1).unwrap();
    kb.parse::<u64>().unwrap() * 1024
}

#[test]
fn peak_memory_stays_inside_admitted_bytes_per_cell() {
    let before = peak_rss();
    let params = PlaceParams {
        seed: 42,
        density_per_km2: 15,
    };
    let grid = synthetic::landscape(params.seed).unwrap();
    let society = run(&grid, params).unwrap();
    tektomancer_settle::write(&temp::Temp::new(), &grid, params.seed, &society).unwrap();
    let cells = (grid.width * grid.height) as u64;
    let grown = peak_rss().saturating_sub(before);
    let per_cell = grown.saturating_sub(FIXED_BYTES) / cells;
    assert!(per_cell <= BYTES_PER_CELL, "{per_cell} B a cell");
}
