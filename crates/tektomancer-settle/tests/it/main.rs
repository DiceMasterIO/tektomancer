//! Integration tests of the settlement stage.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]

mod files;
#[path = "../../../../tests/support/golden.rs"]
mod golden;
mod no_libm;
mod pinned;
mod render;
mod rules;
mod sites;
#[path = "../../../../tests/support/temp.rs"]
mod temp;
#[path = "../../../../tests/support/world.rs"]
mod world;

use std::path::Path;
use std::sync::LazyLock;
use tektomancer::{Cover, TerrainKind};
use tektomancer_settle::cost::CostSurface;
use tektomancer_settle::grid::{Grid, MEMORY_BUDGET};
use tektomancer_settle::model::{Settlement, Tier};
use tektomancer_settle::output::{json_bytes, SettlementsFile};
use tektomancer_settle::{encode, run, synthetic, PlaceParams, Society, SOCIETY_DIR};
use temp::Temp;

fn params(seed: u64, density_per_km2: u32) -> PlaceParams {
    PlaceParams {
        seed,
        density_per_km2,
    }
}

struct Fixture {
    grid: Grid,
    society: Society,
    files: Vec<(&'static str, Vec<u8>)>,
}

fn settle(p: PlaceParams) -> Fixture {
    let grid = synthetic::landscape(p.seed).unwrap();
    let society = run(&grid, p).unwrap();
    let files = encode(Path::new("society"), &grid, p.seed, &society).unwrap();
    Fixture {
        grid,
        society,
        files,
    }
}

/// The synthetic landscape of seed 42, settled.
static SYN: LazyLock<Fixture> = LazyLock::new(|| settle(params(42, 15)));

/// What the overlay reads of [`SYN`].
fn overlay_input() -> tektomancer_settle::render::Society {
    let dir = Temp::new();
    let society = dir.join(SOCIETY_DIR);
    tektomancer_settle::write(&society, &SYN.grid, 42, &SYN.society).unwrap();
    tektomancer_settle::render::Society::read(&dir).unwrap()
}

/// `settlements.json` without its stamp, which names the build.
fn unstamped(name: &str, bytes: &[u8]) -> Vec<u8> {
    if name != "settlements.json" {
        return bytes.to_vec();
    }
    let mut file: SettlementsFile = serde_json::from_slice(bytes).unwrap();
    assert!(file.stamp.take().is_some());
    json_bytes(Path::new(name), &file).unwrap()
}

/// Turns the cells of a rectangle into warm, moist, level grass.
fn grass(g: &mut Grid, (x0, y0): (i64, i64), (x1, y1): (i64, i64), height_mm: i32) {
    for y in y0..y1 {
        for x in x0..x1 {
            let i = g.at(x, y).unwrap();
            g.terrain[i] = TerrainKind::Land;
            g.cover[i] = Cover::Grass;
            g.height_mm[i] = height_mm;
            g.temp_cc[i] = 1100;
            g.moisture[i] = 150;
            g.har_dm[i] = 50;
            g.slope_md[i] = 1000;
        }
    }
}

fn sea(w: usize, h: usize) -> Grid {
    Grid::sea(w, h, MEMORY_BUDGET).unwrap()
}

fn land(w: usize, h: usize, height_mm: i32) -> Grid {
    let mut g = sea(w, h);
    grass(&mut g, (0, 0), (w as i64, h as i64), height_mm);
    g
}

/// A cost surface that knows only land from water.
fn flat_cost(g: &Grid) -> CostSurface {
    let base = (0..g.len())
        .map(|i| if g.is_land(i) { 100 } else { 0 })
        .collect();
    CostSurface { base }
}

fn town(id: u64, x: u32, y: u32, people: u32) -> Settlement {
    Settlement::bare(id, x, y, Tier::Town, people)
}

fn village(id: usize, x: u32, y: u32, people: u32) -> Settlement {
    Settlement::bare(id as u64, x, y, Tier::Village, people)
}
