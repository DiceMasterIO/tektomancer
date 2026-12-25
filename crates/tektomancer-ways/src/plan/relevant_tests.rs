//! Review round 2 #36: planning only [`relevant_roads`] draws the window
//! exactly as planning every road does.

use super::relevant_roads;
use crate::input::{Crossing, CrossingKind, FnTerrain, RiverChannel, Road, RoadClass};
use crate::plan::{build_inner, Window};
use crate::standing::Standing;
use tektomancer_tactical::TacticalLayout;

fn road(id: u64, class: RoadClass, points: &[[i64; 2]]) -> Road {
    let segments = vec![points.to_vec()];
    Road {
        id,
        class,
        segments,
        wealth: 120,
    }
}

#[test]
fn planning_the_relevant_roads_draws_as_planning_all() {
    use RoadClass::{Footpath, Highway, Road as Plain, Track};
    // Hilly, so far roads get switchbacks too.
    let t = FnTerrain {
        height: |x: f64, y: f64| 40.0 + 25.0 * (x / 90.0).sin() * (y / 70.0).cos() + 0.02 * y,
        channels: vec![RiverChannel {
            id: 1,
            centreline: (-10..=20).map(|k| [50.0, f64::from(k) * 20.0]).collect(),
            width_m: 20.0,
            depth_m: 2.8,
        }],
    };
    let mut roads = vec![
        // Runs 1.2 km on: its far end is a junction with roads 3 and 0.
        road(1, Highway, &[[-1000, 52], [0, 40], [100, 34], [1200, 24]]),
        road(2, Track, &[[80, 35], [86, -40], [90, -300]]),
        road(3, Track, &[[1200, 25], [1600, 300], [2400, 900]]),
        road(4, Footpath, &[[2401, 901], [2600, 1500]]),
        road(0, Highway, &[[1200, -3000], [1200, 3000]]),
        // Just beyond the margin.
        road(5, Plain, &[[-700, -700], [-900, -1400]]),
    ];
    // Far away: a steep network that must cost the window nothing.
    roads.extend((0..60_i64).map(|k| {
        let x = 20_000 + 150 * k;
        road(
            100 + k.unsigned_abs(),
            Plain,
            &[[x, 0], [x + 40, 900], [x, 1800]],
        )
    }));
    let win = Window::new([0.0, 0.0], 64, 64).unwrap();
    let keep = relevant_roads(win, &roads);
    let kept = roads.iter().zip(&keep).filter(|(_, &k)| k);
    let mut kept: Vec<u64> = kept.map(|(r, _)| r.id).collect();
    kept.sort_unstable();
    assert_eq!(kept, [0, 1, 2, 3, 4]);

    let bridge = [Crossing {
        id: 1,
        kind: CrossingKind::Bridge,
        water: "river".into(),
        x_m: 50,
        y_m: 37,
        width_m: 20,
        order: 3,
        road_class: Highway,
        river: String::new(),
    }];
    let [some, all] = [true, false].map(|filter| {
        let standing = Standing::default();
        let plan = build_inner(win, &roads, &bridge, &t, 7, &standing, filter);
        let mut l = TacticalLayout::new("t", 64, 64, "grass");
        let sidecar = crate::raster::apply(&mut l, &plan, &t, 7, &standing);
        (l, sidecar)
    });
    assert_eq!(some, all);
}
