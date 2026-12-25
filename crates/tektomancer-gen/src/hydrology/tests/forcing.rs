//! Monthly rain, temperature and evaporation (logic/02 step 4).
use super::{place, prepared, refuses};
use crate::continent::{climate::ContinentClimate, ContinentGrid};
use crate::golden;
use crate::hydrology::budget::BudgetError::{InvalidForcing, Overflow};
use crate::hydrology::budyko::RunoffModel::{Budyko, HalfRain};
use crate::hydrology::forcing::{apportion, hamon_um, profile_year, LatitudeMilli, YearForcing};
use crate::hydrology::forcing_sample::ForcingWindow;
use crate::hydrology::physics::SolvePhysics;
use tektomancer_core::hydrology::HydrologyDomain;
use tektomancer_core::{AreaCoord, ClimateRegime, LatitudeBand, RainfallMm, TempCentiC};

/// Review 3.2-1: with half the rain as the most a cell can lose, runoff never
/// falls below half; Fu's curve leaves 12% at `E/P` = 2 and 0.15% far beyond.
#[test]
fn recipe_9_runoff_follows_budyko() {
    for (e, half, fu) in [
        (0, 0, 0),
        (125_000, 125_000, 123_275),
        (1_000_000, 500_000, 694_488),
        (1_100_000, 500_000, 723_403),
        (2_000_000, 500_000, 879_043),
        (12_000_000, 500_000, 992_782),
        (32_000_000, 500_000, 998_504),
        (400_000_000, 500_000, 998_504),
    ] {
        assert_eq!(HalfRain.land_loss(1_000_000, e), half, "{e}");
        assert_eq!(Budyko.land_loss(1_000_000, e), fu, "{e}");
    }
    assert_eq!(Budyko.land_loss(0, 9), 0);
    // The integer curve never loses more than there is to evaporate.
    assert!((0..4_000).all(|e| Budyko.land_loss(1_000, e) <= e));
    assert_eq!(SolvePhysics::for_recipe(8), SolvePhysics::default());
    assert_eq!(SolvePhysics::for_recipe(9).runoff, Budyko);
}

#[test]
fn hamon_evaporation() {
    // 1397 x 17 311 ug/m3 x 30 days of 12 h over 10^7, and the warmest month.
    let of = |centi, days: u32| hamon_um(TempCentiC::new(centi), days << 24).ok();
    assert_eq!(of(2_000, 30), Some(72_308));
    assert_eq!(of(5_000, 124), Some(1_397_750));
    assert_eq!([of(0, 30), of(-10_000, 30)], [Some(0); 2]);
    assert_eq!([of(5_001, 30), of(-10_001, 30), of(1, 125)], [None; 3]);
    let known = |lat| LatitudeMilli::new(lat).is_ok();
    assert!(known(80_000) && known(-80_000) && !known(80_001) && !known(-80_001));
}

#[test]
fn shares_go_to_the_largest_remainders() {
    let share = |by, total| apportion([5, 7, 7, 1], by, total);
    assert_eq!(share(4, 6), Ok([2, 2, 2, 0]), "ties go to the first");
    assert_eq!(share(4, 5), Ok([1, 2, 2, 0]));
    for (by, total) in [(0, 5), (4, 2), (4, 8)] {
        assert!(matches!(share(by, total), Err(InvalidForcing(_))));
    }
    let huge = apportion([1 << 40], 1, 5);
    assert!(matches!(huge, Err(Overflow(_))));
}

fn year(lat: i32, coast_km: u16, rain: u16, centi: i16) -> YearForcing {
    let (lat, rain) = (LatitudeMilli::new(lat).unwrap(), RainfallMm::new(rain));
    profile_year(lat, coast_km, rain, TempCentiC::new(centi)).unwrap()
}
/// Rain, temperature and evaporation of every month.
fn months(y: &YearForcing) -> [[i64; 3]; 12] {
    y.periods.map(|m| {
        let (rain, evaporation) = (m.precip_um.into(), m.evaporation_um.into());
        [rain, m.temperature.raw().into(), evaporation]
    })
}
/// The year's sum of rain, temperature or evaporation.
fn total(y: &YearForcing, what: usize) -> i64 {
    months(y).iter().map(|m| m[what]).sum()
}
fn bytes(y: &YearForcing) -> impl Iterator<Item = u8> {
    let numbers = months(y).into_iter().flatten();
    numbers.flat_map(i64::to_le_bytes)
}

#[test]
fn monthly_profiles() {
    let mut cases = Vec::new();
    for lat in (-80_000..80_000).step_by(11_417).chain([80_000]) {
        let mut out = Vec::new();
        for (coast, rain, centi) in [(0, u16::MAX, 1_200), (150, 800, 2_750), (300, 7, -900)] {
            let y = year(lat, coast, rain, centi);
            assert_eq!(total(&y, 0), i64::from(rain) * 1_000);
            out.extend(bytes(&y));
        }
        cases.push((lat.to_string(), out));
        // No regime switches abruptly between latitudes.
        let near = [lat, (lat - 2).max(-80_000)];
        let [a, b] = near.map(|lat| months(&year(lat, 150, 800, 1_800)));
        for (a, b) in a.iter().zip(b) {
            assert!(a[0].abs_diff(b[0]) <= 20 && a[1].abs_diff(b[1]) <= 1);
        }
    }
    golden::check("hydrology_forcing", cases);
    let [north, south] = [45_383, -45_383].map(|lat| months(&year(lat, 300, 800, 1_200)));
    assert!(north[6][1] > north[0][1] && south[6][1] < south[0][1]);
}

/// A climate of 102 km each way whose rain rises by 20 mm a kilometre eastwards
/// and 10 mm southwards; four cells of the two exported areas lie beyond it.
#[derive(Clone)]
struct Climate {
    climate: ContinentClimate,
    domain: HydrologyDomain,
    area: AreaCoord,
}
impl Climate {
    fn new() -> Self {
        let mut climate = ContinentClimate {
            temperature: vec![],
            rainfall: vec![],
            regime: vec![ClimateRegime::Temperate; 102 * 102],
            ocean: vec![false; 102 * 102],
            ocean_distance_km: vec![],
        };
        for (y, x) in (0..102).flat_map(|y| (0..102).map(move |x| (y, x))) {
            climate.temperature.push(900 + 7 * x + 11 * y);
            climate.rainfall.push((600 + 20 * x + 10 * y) as u16);
            climate.ocean_distance_km.push((5 * x + y) as u16);
        }
        Self {
            climate,
            domain: prepared::domain(102, 102).hydrology(),
            area: AreaCoord::new(0, 0),
        }
    }
    fn window(&mut self) -> Result<ForcingWindow, crate::hydrology::budget::BudgetError> {
        let grid = ContinentGrid::from_heights(102, 102, vec![0; 102 * 102]).unwrap();
        let band = LatitudeBand::new(35, 55);
        ForcingWindow::for_area(&grid, &self.climate, band, self.domain, self.area)
    }
}

#[test]
fn every_window_samples_the_same_climate() {
    let mut windows = Vec::new();
    for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        let mut c = Climate::new();
        c.area = AreaCoord::new(x, y);
        windows.push(c.window().unwrap());
    }
    let at = |i: usize, x, y| windows[i].sample(place(x, y));
    let mut out = Vec::new();
    for x in (0..1_010).step_by(101).chain([510, 511, 512, 519]) {
        for y in (0..1_010).step_by(127).chain([511, 512]) {
            let samples: Vec<_> = (0..4).filter_map(|i| at(i, x, y).ok()).collect();
            assert!(samples.iter().all(|s| *s == samples[0]), "{x},{y}");
            // Rain that rises evenly between the kilometres is met exactly.
            let rain = 600_000 + 2_000 * i64::from(x) + 1_000 * i64::from(y);
            assert_eq!(total(&samples[0], 0), rain, "{x},{y}");
            out.extend(bytes(&samples[0]));
        }
    }
    golden::check("hydrology_climate", [("samples".to_owned(), out)]);
    // The last kilometre has no neighbour and holds its value, also beyond it.
    let corner = at(3, 1_010, 1_010);
    assert!(corner.is_ok() && at(3, 1_019, 1_019) == corner);
    assert_eq!(at(3, 1_023, 1_023), corner);
    assert!(at(3, 1_024, 900).is_err() && at(3, 900, 1_024).is_err());
    assert!(at(1, 509, 0).is_err() && at(0, 530, 0).is_err());
}

#[test]
fn a_finished_temperature_only_changes_evaporation() {
    let (w, at) = (Climate::new().window().unwrap(), place(123, 45));
    let rain = total(&w.sample(at).unwrap(), 0);
    for (centi, evaporation) in [(-655, 129_190), (655, 506_280)] {
        let annual = TempCentiC::new(centi);
        let y = w.sample_with_annual_temperature(at, annual).unwrap();
        assert_eq!([0, 1].map(|i| total(&y, i)), [rain, 12 * i64::from(centi)]);
        assert_eq!(total(&y, 2), evaporation);
    }
}

#[test]
fn a_window_checks_its_grid_and_area() {
    let changes = changes! { c: Climate =>
        "forcing domain bounds": c.domain.width_cells = 1_019, c.domain.width_cells = 1_025,
            c.domain.height_cells = 1_019, c.domain.height_cells = 1_025;
        "climate grid shape": c.climate.rainfall.pop(), c.climate.temperature.pop(),
            c.climate.ocean_distance_km.pop();
        "negative area column": c.area.x = -1;
        "negative area row": c.area.y = -1;
        "area outside forcing domain": c.area.x = 2, c.area.y = 2;
        "area column overflow": c.area.x = i32::MAX;
        "area row overflow": c.area.y = i32::MAX;
    };
    refuses(&Climate::new(), Climate::window, changes);
}
