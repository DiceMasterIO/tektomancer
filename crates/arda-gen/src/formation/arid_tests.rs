//! Recipe-7 arid basins (logic/02 §world-water).

use super::*;
use crate::formation::macro_view::macro_basins;
use crate::formation::tests::case;
use crate::formation::{Recipe, FINE_SPACING_UM};

const KM: i64 = 1_000_000_000;
const CELL: i64 = 100_000_000;

/// The arid basins of a 64 km island holding a closed 16 km bowl, under a
/// uniform climate (none for recipes 5 and 6).
fn classify_island(climate: Option<(i32, i32)>) -> (Vec<(i64, i64)>, Vec<AridBasin>) {
    let mut height = Lattice::new(64, 64, KM).unwrap();
    for (i, z) in height.z.iter_mut().enumerate() {
        let (dx, dy) = ((i % 64) as i64 - 32, (i / 64) as i64 - 32);
        let r = ((dx * dx + dy * dy) as u64).isqrt() as i32;
        *z = match r {
            29.. => -1_000_000,
            17..=28 => 600_000,
            _ => 100_000 + r * r * 1_900,
        };
    }
    let uniform = |value| {
        let mut g = Lattice::new(64, 64, KM).unwrap();
        g.z.fill(value);
        g
    };
    let (runoff, deficit) = climate.unwrap_or_default();
    let (relief, runoff, deficit) = (uniform(0), uniform(runoff), uniform(deficit));
    let ocean =
        crate::formation::basins::lowstand_ocean(&height.z, 64, 64, crate::formation::LOWSTAND_MM)
            .unwrap();
    let view = MacroView {
        height: &height,
        relief: &relief,
        belt: &relief,
        ocean: &ocean,
        seed: 7,
        extent_um: (63 * KM, 63 * KM),
        v6: true,
        water: climate.map(|_| (&runoff, &deficit)),
        recipe: if climate.is_some() {
            Recipe::V7
        } else {
            Recipe::V6
        },
    };
    let d = FINE_SPACING_UM << 5;
    let n = (63 * KM / d) as usize + 1;
    let sinks = macro_basins(&view, n, n, d).unwrap();
    let arid = classify(&view, (n, n, d), &sinks).unwrap();
    (sinks, arid)
}

#[test]
fn only_a_dry_climate_makes_a_basin_terminal() {
    // (runoff, extra loss from standing water) in mm: subtropical,
    // temperate, no water balance.
    let (sinks, arid) = classify_island(Some((150, 950)));
    assert_eq!((sinks.len(), arid.len()), (1, 1), "{arid:?}");
    let b = arid[0];
    assert_eq!(b.sink, sinks[0]);
    assert!(b.inflow * 1_000 < b.capacity * ARID_PERMILLE, "{b:?}");
    assert!(b.lake_m2 > 0 && b.lake_m2 < b.pan_m2, "{b:?}");
    for climate in [Some((600, 100)), None] {
        assert!(classify_island(climate).1.is_empty(), "{climate:?}");
    }
    assert_eq!(
        [500, 150, 0, 5_000].map(weight),
        // Nominal 500 mm, a floor of 16 and a cap of four times.
        [256, 76, 16, 1_024]
    );
    crate::golden::check("form_arid", [case("basin", &arid)]);
}

fn pan(sink: (i64, i64), lake: i64, pan: i64) -> AridBasin {
    AridBasin {
        sink: (sink.0 * CELL, sink.1 * CELL),
        inflow: 1,
        capacity: 10,
        lake_m2: lake * 10_000,
        pan_m2: pan * 10_000,
    }
}

#[test]
fn playas_fill_the_floor_and_stop_at_the_spill() {
    // A cone falling to a sink at its centre, a side valley to the east.
    let mut cone = Lattice::new(81, 81, CELL).unwrap();
    for (i, z) in cone.z.iter_mut().enumerate() {
        let (dx, dy) = ((i % 81) as i64 - 40, (i / 81) as i64 - 40);
        let valley = if dy.abs() <= 1 && dx > 0 {
            2_000 * dx
        } else {
            0
        };
        *z = (5_000 + 600 * (dx * dx + dy * dy) - valley) as i32;
    }
    let before = cone.clone();
    let mut features = WaterFeatures::default();
    let basin = pan((40, 40), 200, 900);
    let n = carve_pans(&mut cone, &[basin], (3 * CELL, CELL), &mut features).unwrap();
    // Sediment fill: the floor only rises.
    assert!(cone.z.iter().zip(&before.z).all(|(a, b)| a >= b));

    // Two bowls, the eastern one lower: a large pan stays west of the rim.
    let mut two = Lattice::new(61, 21, CELL).unwrap();
    for (i, z) in two.z.iter_mut().enumerate() {
        let (x, y) = ((i % 61) as i64, (i / 61) as i64 - 10);
        let bowl = |cx: i64, floor: i64| floor + 300 * ((x - cx).pow(2) + y * y);
        *z = bowl(15, 10_000).min(bowl(45, 1_000)) as i32;
    }
    let before = two.clone();
    let mut spilled = WaterFeatures::default();
    let basin = pan((15, 10), 10, 10_000);
    carve_pans(&mut two, &[basin], (CELL * 3 / 2, CELL), &mut spilled).unwrap();
    assert!((0..two.z.len()).all(|i| i % 61 < 31 || two.z[i] == before.z[i]));
    assert_ne!(two.z, before.z);
    crate::golden::check(
        "form_playa",
        [
            case("cone", &(n, cone.z, features)),
            case("spill", &(two.z, spilled)),
        ],
    );
}
