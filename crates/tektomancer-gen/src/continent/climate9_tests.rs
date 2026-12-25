use super::*;
use crate::formation::tests::case;

const MID: LatitudeBand = LatitudeBand::new(44, 46);

fn strip(w: i32, h: i32, height: impl Fn(i32) -> i32) -> ContinentGrid {
    let heights = (0..w * h).map(|i| height(i % w)).collect();
    ContinentGrid::from_heights(w, h, heights).unwrap()
}

/// Reviews 3.2-2, -3, -4 and -17: a wide flat continent, a 300 m plateau
/// coast and a 1,500 m range, the last also in the trade winds.
#[test]
fn recipe_9_climates_are_pinned() {
    let flat = strip(1_600, 5, |x| match x {
        4..=1_598 => 50_000,
        _ => -1_000_000,
    });
    let plateau = strip(200, 9, |x| match x {
        20..=198 => 300_000,
        _ => -1_000_000,
    });
    let range = strip(300, 9, |x| match x {
        20..=279 => (1_500_000 - (x - 150).abs() * 30_000).max(100_000),
        _ => -1_000_000,
    });
    let trades = LatitudeBand::new(18, 22);
    crate::golden::check(
        "cont_climate9",
        [
            case("flat", &climate_recipe9(&flat, MID)),
            case("plateau", &climate_recipe9(&plateau, MID)),
            case("range", &climate_recipe9(&range, MID)),
            case("range_trades", &climate_recipe9(&range, trades)),
        ],
    );
}

#[test]
fn trade_winds_are_easterly_and_continentality_is_capped() {
    let got = [20_000, -20_000, 70_000, 45_000, -35_000].map(easterly);
    assert_eq!(got, [true, true, true, false, false]);
    assert_eq!([100, 5_000].map(continentality_centi), [100, 600]);
    assert_eq!(continentality_centi(795) - continentality_centi(300), 123);
}
