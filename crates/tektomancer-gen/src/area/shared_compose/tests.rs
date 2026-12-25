use super::*;
use crate::hydrology::types::{MarineBoundary, PreparedExtent};
use crate::orchestrator::tests::fixtures::{refusal, Bad};
use tektomancer_core::hydrology::{Litres, ReceivingAccount, SpillConnection};
use tektomancer_core::{AreaCoord, GlobalCell, HeightMm};

/// Area (1, 2) with the state of its water, and the RAM to compose it.
struct Area(PreparedTerrain, Vec<SolvedCell>, GlobalLake, u64);

/// Dry ground 1 m high with 700 mm of rain, but for a lake in the first and
/// the last cell, 10 mm deep, that spills from the first.
fn area() -> Area {
    let mut prepared = PreparedTerrain {
        area: AreaCoord::new(1, 2),
        valid: PreparedExtent {
            width: 512,
            height: 512,
            boundary: MarineBoundary::default(),
        },
        heights: vec![HeightMm::new(1_000); COUNT],
        annual_rain: vec![RainfallMm::new(700); COUNT],
        temperature_base_centi: vec![2_000; COUNT],
    };
    let mut water = vec![SolvedCell::default(); COUNT];
    for cell in [0, COUNT - 1] {
        prepared.heights[cell] = HeightMm::new(990);
        water[cell].lake = Some(BasinId(3));
    }
    let outlet = SpillConnection {
        from: GlobalCell { x: 512, y: 1_024 },
        to: None,
        sill: HeightMm::new(1_000),
        receiving: ReceivingAccount::DomainExport,
    };
    let lake = GlobalLake {
        basin: BasinId(3),
        surface: HeightMm::new(1_000),
        deepest_bed: HeightMm::new(990),
        submerged_cells: 2,
        outlet: Some(outlet),
        annual_outflow: Litres(31_536_000),
        mean_outflow: DischargeMilli::new(1),
    };
    Area(prepared, water, lake, required_ram(1).unwrap())
}

fn compose(Area(prepared, water, lake, ram): &Area) -> Result<(AreaCells, Vec<Lake>), String> {
    let lakes = std::slice::from_ref(lake);
    let composed = compose_shared_with(prepared, water, lakes, *ram, None);
    composed.map_err(|error| error.to_string())
}

/// Ground `hand_mm` above a stream of `discharge`; with an order, the stream.
fn solved(order: u8, hand_mm: u32, discharge: u64) -> SolvedCell {
    SolvedCell {
        order,
        discharge: DischargeMilli::new(if order > 0 { discharge } else { 0 }),
        hand_mm,
        hand_discharge: DischargeMilli::new(if order > 0 { 0 } else { discharge }),
        ..SolvedCell::default()
    }
}

/// Land takes its lapse from its own height, below the sea too, and the sea
/// from sea level. Water keeps no rain, and marsh needs a stream of 0.2 m³/s
/// less than a metre below.
#[test]
fn cells_follow_their_water() {
    use Cover::{Bare, Grass, Marsh};
    let (dry, low) = (SolvedCell::default(), -1_000_000);
    let marine = true;
    let cases = [
        (low, dry, (Grass, 2_650, 700, 0)),
        (low, SolvedCell { marine, ..dry }, (Bare, 2_000, 0, 0)),
        (i32::MAX, dry, (Grass, -30_000, 700, 0)),
        (i32::MIN, dry, (Grass, 30_000, 700, 0)),
        (0, solved(2, 0, 25_000), (Grass, 2_000, 700, 200)),
        (0, solved(0, 999, 200), (Marsh, 2_000, 700, 0)),
        (0, solved(0, 999, 199), (Grass, 2_000, 700, 0)),
        (0, solved(0, 1_000, 200), (Grass, 2_000, 700, 0)),
    ];
    let mut area = area();
    for (x, (height, water, _)) in (2..).step_by(4).zip(cases) {
        (area.0.heights[x], area.1[x]) = (HeightMm::new(height), water);
    }
    let (cells, lakes) = compose(&area).unwrap();
    for (x, (.., expected)) in (2..).step_by(4).zip(cases) {
        let cell = cells.get(CellCoord::new(x, 0).unwrap());
        let weather = (cell.temperature.raw(), cell.rainfall.raw());
        let width = cell.watercourse_width_dm;
        assert_eq!((cell.cover, weather.0, weather.1, width), expected);
    }
    // The first case is a pit 1 km deep in flat ground.
    for (x, slope, aspect) in [(3, 63_435, 315), (9, 0, 0)] {
        let cell = cells.get(CellCoord::new(x, 1).unwrap());
        assert_eq!((cell.slope_milli_deg, cell.aspect_deg), (slope, aspect));
    }
    let outlet = CellCoord::new(0, 0);
    let lake = (lakes[0].outlet, lakes[0].depth_mm, lakes[0].cells.len());
    assert_eq!(lake, (outlet, 10, 2));
    // Another area holds the outlet, or nothing flows out.
    area.2.outlet.as_mut().unwrap().from.x = 1_024;
    assert_eq!(compose(&area).unwrap().1[0].outlet, None);
    area.2.outlet.as_mut().unwrap().from.x = 512;
    (area.2.annual_outflow, area.2.mean_outflow) = (Litres(0), DischargeMilli::new(0));
    assert_eq!(compose(&area).unwrap().1[0].outlet, None);
}

#[test]
fn inconsistent_areas_are_refused() {
    let changes: [Bad<Area>; 23] = [
        (|a| a.0.valid.width = 511, "shape"),
        (|a| a.0.valid.height = 511, "shape"),
        (|a| a.0.heights.truncate(9), "shape"),
        (|a| a.0.annual_rain.truncate(9), "shape"),
        (|a| a.0.temperature_base_centi.truncate(9), "shape"),
        (|a| a.1.truncate(9), "shape"),
        (|a| a.0.area.x = -1, "shape"),
        (|a| a.0.area.y = -1, "shape"),
        (|a| a.0.area.x = i32::MAX, "extent"),
        (|a| a.2.deepest_bed = a.2.surface, "geometry"),
        (|a| a.2.submerged_cells = 0, "geometry"),
        (|a| a.2.annual_outflow = Litres(1), "geometry"),
        (|a| a.2.outlet = None, "geometry"),
        (|a| a.3 -= 1, "limit"),
        (|a| a.1[1].marine = true, "positive marine bed"),
        (|a| a.1[0].marine = true, "overlaps"),
        (|a| a.1[1].lake = Some(BasinId(4)), "missing global lake"),
        (|a| a.1[1].lake = Some(BasinId(3)), "member"),
        (|a| a.0.heights[0] = HeightMm::new(989), "member"),
        (|a| a.1[0].drainage_cells = 1, "standing"),
        (|a| a.1[1] = solved(1, 0, 39), "initiation"),
        (|a| a.1[1] = solved(1, 1, 40), "HAND"),
        (|a| a.1[1] = solved(1, 0, u64::MAX), "width"),
    ];
    for (change, reason) in changes {
        let mut area = area();
        change(&mut area);
        let refused = refusal(compose(&area));
        assert!(refused.contains(reason), "{reason}: {refused}");
    }
    let Area(prepared, water, lake, _) = area();
    let twice = [lake.clone(), lake];
    let refused = compose_shared_with(&prepared, &water, &twice, u64::MAX, None);
    assert!(refusal(refused).ends_with("lake order"));
}
