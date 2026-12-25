use super::*;
use crate::continent::ContinentGrid;
use crate::formation::tests::case;
use tektomancer_core::LatitudeBand;

fn grid(height: impl Fn(i32, i32) -> i32) -> ContinentGrid {
    ContinentGrid {
        width: 10,
        height: 10,
        height_mm: (0..100).map(|i| height(i % 10, i / 10)).collect(),
    }
}

const BAND: LatitudeBand = LatitudeBand::new(35, 55);

#[test]
fn climates_are_pinned() {
    // Sea, plain, ridge, plain: the lee is drier (logic/01 §Q6).
    let ridge = grid(|x, _| match x {
        0..=1 => -1_000,
        5 => 2_500_000,
        _ => 200_000,
    });
    let peaks = grid(|x, _| match x {
        5 => 200_000,
        6 => 3_500_000,
        _ => -1_000,
    });
    // An enclosed below-sea bowl is not ocean.
    let bowl = grid(|x, y| {
        if x == 0 || x == 9 || y == 0 || y == 9 {
            -100_000
        } else if (3..=6).contains(&x) && (3..=6).contains(&y) {
            -50_000
        } else {
            100_000
        }
    });
    let shadow = climate(&ridge, BAND);
    assert!(shadow.rainfall[54] > shadow.rainfall[57]);
    let sea = climate(&grid(|_, _| -100_000), BAND);
    assert!(sea.rainfall.iter().all(|&p| p > 0));
    let high = climate(&peaks, BAND);
    // logic/01 §Q6: 6.5 °C per km.
    assert_eq!(high.temperature[55] - high.temperature[56], 2_145);
    crate::golden::check(
        "cont_climate",
        [
            case("ridge", &shadow),
            case("peaks", &high),
            case("bowl", &climate(&bowl, BAND)),
            case("open_sea", &sea),
        ],
    );
}

#[test]
fn sea_level_temperature_follows_latitude() {
    let got = [-55_000, 55_000, 35_000, 0].map(sea_level_centi);
    assert_eq!(got, [600, 600, 1800, 2779]);
}

#[test]
fn diagonal_contact_joins_the_ocean() {
    let ocean = ocean_mask(&grid(|x, y| if x == y { -1 } else { 1 }));
    assert_eq!((ocean[55], ocean[54]), (true, false));
}

#[test]
fn condensation_is_removed_once_before_recharge() {
    for m in [0, M_SAT / 2, M_SAT] {
        for (climb, ocean) in [0, 100_000, 1_000_000]
            .into_iter()
            .flat_map(|c| [(c, false), (c, true)])
        {
            let (after, p, recharge) = exchange(m, climb, ocean);
            assert_eq!(m + recharge, after + p);
            assert!(after <= M_SAT);
            assert!(ocean || recharge == 0);
        }
    }
}
