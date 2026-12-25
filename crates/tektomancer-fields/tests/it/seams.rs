//! Windows of one place agree with each other (logic/09 §reservations).

use crate::{window, FieldsWindow};
use std::collections::BTreeSet;
use tektomancer_fields::synthetic;
use tektomancer_tactical::layout::{AssetRef, EdgeAxis};

/// Everything a window says inside `rect` (global squares), keyed globally.
fn inside(w: &FieldsWindow, (x0, y0, x1, y1): (i64, i64, i64, i64)) -> BTreeSet<String> {
    let [ox, oy] = w.sidecar.origin_square;
    let within = |x: i64, y: i64| x >= x0 && y >= y0 && x < x1 && y < y1;
    let mut out = BTreeSet::new();
    let width = i64::from(w.layout.width);
    for (i, (sq, rules)) in w.layout.squares.iter().zip(&w.sidecar.squares).enumerate() {
        let (x, y) = (ox + i as i64 % width, oy + i as i64 / width);
        if within(x, y) {
            out.insert(format!("{x},{y} {sq:?} {rules:?}"));
        }
    }
    for wall in &w.layout.walls {
        let (x, y) = (ox + i64::from(wall.x), oy + i64::from(wall.y));
        // An edge on the far side of the rectangle belongs to it too.
        let (fx, fy) = match wall.axis {
            EdgeAxis::Vertical => (x1 + 1, y1),
            EdgeAxis::Horizontal => (x1, y1 + 1),
        };
        if x >= x0 && y >= y0 && x < fx && y < fy {
            out.insert(format!(
                "{:?} {x},{y} {:?} {}",
                wall.axis, wall.kind, wall.kit
            ));
        }
    }
    for p in &w.layout.placements {
        let at = |v: f32, o: i64| o * 64 + (f64::from(v) * 64.0).round() as i64;
        let (x, y) = (at(p.x, ox), at(p.y, oy));
        if within(x.div_euclid(64), y.div_euclid(64)) {
            let id = match &p.asset {
                AssetRef::Id(id) => id.clone(),
                q @ AssetRef::Query { .. } => format!("{q:?}"),
            };
            out.insert(format!("{x},{y} {id} {} {}", p.rotation, p.mirror));
        }
    }
    out
}

/// The squares two windows share.
fn shared(a: &FieldsWindow, b: &FieldsWindow) -> (i64, i64, i64, i64) {
    let rect = |w: &FieldsWindow| {
        let [x, y] = w.sidecar.origin_square;
        (
            x,
            y,
            x + i64::from(w.layout.width),
            y + i64::from(w.layout.height),
        )
    };
    let (a, b) = (rect(a), rect(b));
    (a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3))
}

#[test]
fn overlapping_and_tiled_windows_agree() {
    for s in synthetic::all() {
        let big = window(&s, (0, 0), 128, 128);
        let parts = [
            ((53, 37), 128),
            ((0, 0), 64),
            ((64, 0), 64),
            ((0, 64), 64),
            ((64, 64), 64),
        ];
        for (at, side) in parts {
            let part = window(&s, at, side, side);
            let rect = shared(&big, &part);
            let (a, b) = (inside(&big, rect), inside(&part, rect));
            assert!(!a.is_empty());
            let diff: Vec<_> = a.symmetric_difference(&b).take(3).collect();
            assert!(diff.is_empty(), "{} at {at:?}: {diff:?}", s.name);
        }
    }
}
