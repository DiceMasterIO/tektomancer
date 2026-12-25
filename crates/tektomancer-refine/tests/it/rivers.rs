//! Channels at square scale (logic/09 §linear-features).

use crate::{cells, hillside, land, recipe9, MID, SIDE};
use tektomancer_core::{DischargeMilli, HeightMm, TerrainKind};
use tektomancer_refine::context::Ctx;
use tektomancer_refine::region::{RiverStyle, WaterRegion};
use tektomancer_refine::rivers::{cell_pieces, pieces};
use tektomancer_refine::source::Edge;
use tektomancer_refine::terrain::{physical, Phys, Water};
use tektomancer_refine::{CellKey, GridSource, Source};

/// A plain falling south-east with a river (2,3) → (3,3) ↘ (4,4) → (5,4),
/// met by a brook from (4,5). Cell (4,3) is lower than (3,4), so the diagonal
/// step runs through it.
pub fn diagonal() -> GridSource {
    let course = [(2, 3), (3, 3), (4, 4), (5, 4)];
    let mut src = land(|x, y, c| {
        let height = if (x, y) == (4, 3) { 52 } else { 60 - x - y };
        c.height = HeightMm::new(1_000 * i32::try_from(height).unwrap());
        if course.contains(&(x, y)) {
            c.watercourse_order = 2;
            c.watercourse_width_dm = 60;
            c.discharge = DischargeMilli::new(2_000);
            c.height_above_river_dm = 0;
        }
    });
    join(&mut src, &course, 60);
    join(&mut src, &[(4, 5), (4, 4)], 8);
    src
}

/// Adds a channel along `course`, `dm` decimetres wide and widening.
fn join(src: &mut GridSource, course: &[(i64, i64)], dm: u32) {
    for step in course.windows(2) {
        let [from, to] = [step[0], step[1]].map(|(x, y)| CellKey::new(x, y));
        src.add_edge(Edge {
            from,
            to,
            from_width_dm: dm,
            to_width_dm: dm + 10,
            discharge_milli: u64::from(dm) * 30,
        });
    }
}

/// A torrent falling 60 m a cell, and a tarn on the slope beside it.
pub fn gorge() -> GridSource {
    let mut src = land(|x, y, c| {
        hillside(c, x, 60, 600);
        if y == 4 {
            (c.watercourse_order, c.watercourse_width_dm) = (2, 60);
        }
        if (x, y) == (4, 3) {
            c.terrain = TerrainKind::Lake;
        }
    });
    join(&mut src, &[(2, 4), (3, 4), (4, 4), (5, 4), (6, 4)], 60);
    src
}

/// The same river with formed thalwegs, as recipe 9 stores them.
pub fn formed() -> GridSource {
    let mut src = recipe9(diagonal());
    src.set_thalweg(CellKey::new(2, 3), -160, -160);
    src.set_thalweg(CellKey::new(3, 3), 120, -200);
    src.set_thalweg(MID, -90, 260);
    src
}

/// The physical squares of a cell.
fn squares_of(src: &GridSource, cell: CellKey) -> Vec<(i64, i64, Phys)> {
    let ctx = Ctx::gather(src, cell).unwrap();
    let grid = physical(&ctx, &pieces(&ctx), cell.x * 64, cell.y * 64, 64);
    let at = |((x, y), p): (_, &Phys)| (cell.x * 64 + x, cell.y * 64 + y, *p);
    cells(64).zip(&grid.data).map(at).collect()
}

/// A diagonal step crosses the lower cell beside both, never the corner the
/// four cells share, here global square 256,256.
#[test]
fn a_diagonal_step_runs_through_its_via_cell() {
    let wet = [(4, 3), (3, 4), (3, 3), (4, 4)].map(|(x, y)| {
        let mut squares = squares_of(&diagonal(), CellKey::new(x, y));
        squares.retain(|s| s.2.water == Water::River);
        let corner = |s: &(i64, i64, _)| (s.0 - 256).abs().max((s.1 - 256).abs()) <= 2;
        assert!(!squares.iter().any(corner), "{x},{y}");
        squares.len()
    });
    assert!(wet[0] > 20 && wet[1] == 0, "{wet:?}");
}

/// The drawn channel passes through the thalweg the terrain was formed with.
#[test]
fn channels_pass_through_the_formed_thalwegs() {
    let src = formed();
    let ctx = Ctx::gather(&src, MID).unwrap();
    for (x, y) in cells(SIDE) {
        let cell = CellKey::new(x, y);
        let Some((dx, dy)) = src.thalweg(cell).unwrap() else {
            continue;
        };
        let at = |v: i64, dm: i16| v as f64 * 64.0 + 32.0 + f64::from(dm) / 10.0 / 1.5625;
        let (tx, ty) = (at(x, dx), at(y, dy));
        let points = cell_pieces(&ctx, cell).into_iter().flat_map(|p| p.pts);
        let near = points
            .map(|(u, v)| (u - tx).hypot(v - ty))
            .fold(f64::MAX, f64::min);
        assert!(near < 0.5, "{cell:?}: {near} squares");
    }
}

/// Relief tiles draw channels wider so that they still show: by a factor, and
/// never under a least half-width, measured from the same middle.
#[test]
fn a_style_widens_the_drawn_banks() {
    let src = diagonal();
    let around = (3 * 64, 3 * 64, 4 * 64 - 1, 4 * 64 - 1);
    let region =
        |gain, min_half| WaterRegion::gather(&src, around, RiverStyle { gain, min_half }).unwrap();
    let at = (3.5 * 64.0, 3.5 * 64.0);
    let bank = |region: WaterRegion| region.river(at).unwrap().d;
    let exact = bank(region(1.0, 0.0));
    let half = exact - bank(region(2.0, 0.0));
    assert!(half > 0.5, "{exact} {half}");
    for (gain, min_half, drawn) in [(3.0, 0.0, 3.0 * half), (0.5, 0.0, half), (2.0, 9.0, 9.0)] {
        let found = exact - bank(region(gain, min_half));
        assert!(
            (found - (drawn - half)).abs() < 1e-9,
            "{gain} {min_half}: {found}"
        );
    }
}

/// Ground is shaped within 8 squares of a bank, and no dry square within two
/// squares of the water lies below it (review 3.4-8).
#[test]
fn banks_are_narrow_and_hold_the_water() {
    for (x, y) in [(2, 3), (3, 3), (4, 3), (4, 4)] {
        let squares = squares_of(&diagonal(), CellKey::new(x, y));
        let is = |s: &&(i64, i64, Phys), water| s.2.water == water;
        let river: Vec<_> = squares.iter().filter(|s| is(s, Water::River)).collect();
        for (gx, gy, p) in squares.iter().filter(|s| is(s, Water::Dry)) {
            let shaped = (p.elev_m - p.land_m).abs() > 0.05;
            assert!(!shaped || p.river_d <= 8.0, "{gx},{gy}: {}", p.river_d);
            let beside = river
                .iter()
                .filter(|s| (s.0 - gx).abs().max((s.1 - gy).abs()) <= 2);
            let water = beside.map(|s| s.2.elev_m).fold(f64::MIN, f64::max);
            assert!(p.elev_m >= water - 0.01, "{gx},{gy}: {} {water}", p.elev_m);
        }
    }
}
