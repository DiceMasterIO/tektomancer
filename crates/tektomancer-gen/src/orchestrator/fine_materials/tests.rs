use super::*;
use crate::{golden, orchestrator::tests::fixtures::random};
use tektomancer_core::biome::Frame;
use tektomancer_core::{encode_cells, HeightMm, RainfallMm, TempCentiC};

fn every() -> impl Iterator<Item = CellCoord> {
    let row = |y| (0..512).map(move |x| CellCoord::new(x, y).unwrap());
    (0..512).flat_map(row)
}

/// Every mix of ground, climate, slope and bearing over `drained` cells.
fn varied(drained: impl Fn(u32) -> u32) -> AreaCells {
    let mut random = random();
    let mut pick = |below| u16::try_from(random(below)).unwrap();
    let mut cells = AreaCells::flat(Cell::default());
    for at in every() {
        let ground = [TerrainKind::Land, TerrainKind::Land, TerrainKind::Lake];
        let cell = Cell {
            terrain: ground[usize::from(pick(3))],
            cover: [Cover::Grass, Cover::Marsh][usize::from(pick(2))],
            height: HeightMm::new(i32::from(pick(90)) * 50_000),
            slope_milli_deg: pick(66) * 1_000,
            aspect_deg: pick(361),
            temperature: TempCentiC::new(pick(80).cast_signed() * 50 - 1_500),
            rainfall: RainfallMm::new(pick(80) * 50),
            drainage_area_cells: drained(pick(20).into()),
            ..Cell::default()
        };
        cells.set(at, cell);
    }
    cells
}

#[test]
fn ground_is_pinned() {
    let grown = |mut cells, y, recipe, frame| {
        apply(&mut cells, 42, AreaCoord::new(1, y), recipe, frame);
        cells
    };
    let north = Frame::new(35, 70, 1_536).with_seasons(true);
    let south = Frame::new(-60, -20, 1_536).with_seasons(true);
    let old = grown(varied(|n| 1 << n), 0, 4, north);
    // Contributing areas end in straight lines on flat ground, which the
    // plants must not show (logic/02 §Ground material).
    let dry = grown(varied(|_| 1), 0, 4, north);
    let plants = |cell: &Cell| (cell.moisture, cell.forest_density, cell.cover);
    assert!(every().all(|at| plants(old.get(at)) == plants(dry.get(at))));
    let cases = [
        ("recipe 4", old),
        ("recipe 9 north", grown(varied(|n| 1 << n), 0, 9, north)),
        ("recipe 9 south", grown(varied(|n| 1 << n), 2, 9, south)),
    ];
    let cases = cases.map(|(name, cells)| (name.to_owned(), encode_cells(&cells)));
    golden::check("orch_ground", cases);
}

/// Recipe 9: trees grow in colder places toward the pole, roots hold the soil
/// of a slope of 40°, and frost bares open ground from 30°.
#[test]
fn covers_follow_latitude_and_slope() {
    let at = |latitude, temperature, slope_deg: u16, rainfall, aspect_deg| {
        let mut cell = Cell {
            slope_milli_deg: slope_deg * 1_000,
            aspect_deg,
            temperature: TempCentiC::new(temperature),
            rainfall: RainfallMm::new(rainfall),
            ..Cell::default()
        };
        let frame = Frame::new(latitude, latitude + 1, 2).with_seasons(true);
        super::super::ecology9::derive(&mut cell, 42, 100, 1, frame);
        (cell.cover, cell.forest_density)
    };
    assert_eq!(at(45, -500, 3, 900, 90).0, Cover::Grass);
    assert_eq!(at(66, -500, 3, 900, 90).0, Cover::Forest);
    assert_eq!(at(45, -800, 2, 900, 90).0, Cover::Ice);
    assert_eq!(at(45, 1_000, 40, 900, 90).0, Cover::Forest);
    assert_eq!(at(45, 1_000, 40, 250, 90).0, Cover::Rock);
    assert_eq!(at(45, -300, 32, 900, 90).0, Cover::Rock);
    // The denser woods stand on the slope that faces away from the sun.
    let woods = |latitude, aspect| at(latitude, 1_500, 12, 520, aspect).1;
    assert!(woods(45, 360) > woods(45, 180) && woods(-46, 360) < woods(-46, 180));
}
