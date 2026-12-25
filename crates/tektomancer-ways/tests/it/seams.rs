//! Neighbouring and overlapping windows draw the same ways.

use crate::{braids, bridge, climb, road, sea, wet, Scene};
use std::collections::BTreeSet;
use tektomancer_tactical::layout::{EdgeAxis, TacticalLayout};
use tektomancer_ways::{CrossingKind, RoadClass, WaysOutput};

type Rect = (i64, i64, i64, i64);

/// Everything a window says inside `rect` (global squares), keyed globally.
fn inside((l, out): &(TacticalLayout, WaysOutput), (x0, y0, x1, y1): Rect) -> BTreeSet<String> {
    let [ox, oy] = l.origin.unwrap();
    let within = |x: i64, y: i64| x >= x0 && y >= y0 && x < x1 && y < y1;
    let mut all = BTreeSet::new();
    for (i, (sq, rule)) in l.squares.iter().zip(&out.sidecar.squares).enumerate() {
        let (x, y) = (
            ox + i as i64 % i64::from(l.width),
            oy + i as i64 / i64::from(l.width),
        );
        if within(x, y) {
            all.insert(format!("{x},{y} {sq:?} {rule:?}"));
        }
    }
    for w in &l.walls {
        let (x, y) = (ox + i64::from(w.x), oy + i64::from(w.y));
        // An edge on the far side of the rectangle belongs to it too.
        let (fx, fy) = match w.axis {
            EdgeAxis::Vertical => (x1 + 1, y1),
            EdgeAxis::Horizontal => (x1, y1 + 1),
        };
        if x >= x0 && y >= y0 && x < fx && y < fy {
            all.insert(format!("{:?} {x},{y} {:?} {}", w.axis, w.kind, w.kit));
        }
    }
    for p in &l.placements {
        let (x, y) = (ox as f32 + p.x, oy as f32 + p.y);
        if within(x.floor() as i64, y.floor() as i64) {
            all.insert(format!("{x},{y} {:?} {}", p.asset, p.rotation));
        }
    }
    all
}

#[test]
fn windows_of_one_place_agree() {
    let line = [[-500, 50], [1500, 50]];
    // No channel: the ferry's own runs 300 m either side of the road.
    let far_ferry = Scene::new(vec![road(1, RoadClass::Road, 90, &line)]).crossing(
        CrossingKind::Ferry,
        [500, 50],
        100,
    );
    // (name, scene, window, window) as (north-west square, width, height).
    type Win = ((i64, i64), u32, u32);
    let mut cases: Vec<(&str, Scene, Win, Win)> = vec![
        ("east_west", bridge(), ((0, 0), 128, 48), ((64, 0), 64, 48)),
        (
            "east_west_west",
            bridge(),
            ((0, 0), 128, 48),
            ((0, 0), 64, 48),
        ),
        ("north_south", climb(), ((0, 0), 64, 128), ((0, 64), 64, 64)),
        (
            "far_from_record",
            far_ferry,
            ((256, 0), 128, 270),
            ((300, 230), 32, 32),
        ),
        (
            "raster_river",
            wet(),
            ((0, 0), 128, 128),
            ((64, 32), 128, 128),
        ),
        ("strait", sea(false), ((0, 0), 256, 64), ((128, 0), 128, 64)),
    ];
    for x0 in (64..192).step_by(16) {
        cases.push((
            "braids",
            braids(),
            ((x0, 0), 64, 64),
            ((x0 + 32, 0), 64, 64),
        ));
    }
    for (name, scene, a, b) in cases {
        let rect = |(at, w, h): Win| (at.0, at.1, at.0 + i64::from(w), at.1 + i64::from(h));
        let (p, q) = (rect(a), rect(b));
        let shared = (p.0.max(q.0), p.1.max(q.1), p.2.min(q.2), p.3.min(q.3));
        let a = inside(&scene.draw(a.0, a.1, a.2), shared);
        let b = inside(&scene.draw(b.0, b.1, b.2), shared);
        assert!(!a.is_empty(), "{name}");
        let diff: Vec<_> = a.symmetric_difference(&b).take(3).collect();
        assert!(diff.is_empty(), "{name}: {diff:?}");
    }
}
