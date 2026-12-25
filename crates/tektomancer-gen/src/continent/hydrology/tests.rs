#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]
use super::*;
use crate::continent::climate::climate;
use crate::continent::ContinentGrid;
use crate::formation::tests::case;
use tektomancer_core::LatitudeBand;

/// An island dome on an ocean rim.
fn dome() -> ContinentGrid {
    ContinentGrid {
        width: 20,
        height: 20,
        height_mm: (0..400)
            .map(|i| {
                let d = (i % 20 - 10_i32).abs().max((i / 20 - 10_i32).abs());
                if d >= 8 {
                    -500_000
                } else {
                    1_600_000 - d * 200_000
                }
            })
            .collect(),
    }
}

/// A plane tilted south with a centre trench, sea around it.
fn valley() -> ContinentGrid {
    ContinentGrid {
        width: 40,
        height: 40,
        height_mm: (0..1_600)
            .map(|i| {
                let (x, y) = (i % 40, i / 40);
                if y >= 37 || y == 0 || x == 0 || x == 39 {
                    -500_000
                } else {
                    2_000_000 - y * 40_000 + (x - 20_i32).abs() * 30_000
                }
            })
            .collect(),
    }
}

/// logic/01: land drains to the sea, catchment and discharge never shrink
/// downstream, sea cells hold neither, feeds name earlier rivers.
#[test]
fn drainage_and_rivers_are_pinned_and_consistent() {
    let cases = [("dome", dome()), ("valley", valley())].map(|(name, g)| {
        let hy = hydrology(&g, &climate(&g, LatitudeBand::new(35, 55)));
        let w = g.width() as usize;
        let land = |i: usize| g.get((i % w) as i32, (i / w) as i32).raw() > 0;
        for i in 0..hy.downstream.len() {
            if !land(i) {
                assert_eq!((hy.catchment_km2[i], hy.discharge_l_s[i]), (0, 0));
                continue;
            }
            let (mut at, mut steps) = (i, 0);
            while land(at) {
                let next = hy.downstream[at].expect("a routing dead end") as usize;
                if land(next) {
                    assert!(hy.catchment_km2[next] >= hy.catchment_km2[at]);
                    assert!(hy.discharge_l_s[next] >= hy.discharge_l_s[at]);
                }
                (at, steps) = (next, steps + 1);
                assert!(steps <= hy.downstream.len(), "a cycle from {i}");
            }
        }
        let rivers = extract_rivers(&g, &hy);
        assert!(rivers.iter().all(|r| r.feeds.is_none_or(|f| f < r.id)));
        assert!(name == "dome" || rivers[0].feeds.is_none());
        case(name, &(hy, rivers))
    });
    crate::golden::check("cont_hydrology", cases);
}

#[test]
fn coarse_discharge_and_river_thresholds_scale() {
    assert_eq!(coarse_discharge_l_s(16_000_000 * 65_535), 16_624_809_741);
    assert!(coarse_discharge_l_s(16_000_000 * 19_584) > u64::from(u32::MAX));
    // max(300, land_km2 / 30).
    let got = [1_000, 9_000, 300_000].map(river_threshold_km2);
    assert_eq!(got, [300, 300, 10_000]);
}
