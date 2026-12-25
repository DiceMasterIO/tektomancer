//! Channel coverage against exact fractions and areas worked out by hand.

use super::*;

const WORK: u64 = 250_000_000;

/// The coverage of a pixel in an area image and in an overview, by shapes
/// with their discharge.
fn both(
    shapes: &[(Polygon, u64)],
    (x, y): (u32, u32),
    work: u64,
) -> [Result<Coverage, RenderError>; 2] {
    let shapes = || shapes.iter().map(|(shape, discharge)| (shape, *discharge));
    let area = coverage(shapes(), x, y, &mut WorkBudget::new(work));
    let overview = coverage_overview(shapes(), x, y, &mut WorkBudget::new(work));
    [area, overview]
}

fn why(result: Result<Coverage, RenderError>) -> String {
    let error = result.map_or_else(|e| e.to_string(), |_| "accepted".into());
    error.replace("invalid channel geometry: ", "")
}

/// 96 random unions whose area is known as an exact fraction.
#[test]
fn coverage_matches_exact_fractions() {
    let cases = include_str!("../coverage_fixtures.json");
    let cases: Vec<serde_json::Value> = serde_json::from_str(cases).unwrap();
    assert_eq!(cases.len(), 96);
    for mut case in cases {
        let shapes: Vec<Polygon> = serde_json::from_value(case["polygons"].take()).unwrap();
        let shapes: Vec<_> = shapes.into_iter().map(|shape| (shape, 0)).collect();
        let exact = case["exact_area"].as_f64().unwrap() * 65_535.0;
        for found in both(&shapes, (0, 0), WORK) {
            let alpha = f64::from(found.unwrap().alpha);
            assert!((alpha - exact).abs() <= 1.0, "{exact}: {alpha}");
        }
    }
}

/// The pixels the shapes cover of a grid of 8 by 8, and the rounding to allow
/// for.
fn covered(shapes: &[Polygon]) -> (f64, f64) {
    let (mut total, mut slack) = (0.0, 1e-5);
    for (x, y) in (0..8).flat_map(|y| (0..8).map(move |x| (x, y))) {
        let shapes = shapes.iter().map(|shape| (shape, 1_000));
        let c = coverage(shapes, x, y, &mut WorkBudget::new(WORK)).unwrap();
        total += f64::from(c.alpha) / 65_535.0;
        slack += 1.0 / 131_070.0 + 4.0 * c.roundings as f64 / Q as f64;
    }
    (total, slack)
}

/// Strips, their joins and crossings, in pixels; overlaps count once.
#[test]
fn shapes_have_the_areas_worked_out() {
    let (root, half) = (2_f64.sqrt(), Q / 2);
    let strip = |a: Point, b: Point, from, to| {
        let scaled = |p: Point| (p.0 * Q, p.1 * Q);
        strip(scaled(a), scaled(b), from, to).unwrap()
    };
    let bar = |x0, y0, x1, y1| rectangle(x0 * Q, y0 * Q, x1 * Q, y1 * Q);
    let free = |x, y| strip_free((Q, Q), (x * Q, y * Q), half, half).unwrap().0;
    let across = strip((1, 1), (7, 7), half, half).0;
    let back = strip((1, 7), (7, 1), half, half).0;
    let (first, _, end) = strip((1, 4), (4, 4), half, half);
    let (second, start, _) = strip((4, 4), (4, 7), half, half);
    let join = hull(end.into_iter().chain(start).collect()).unwrap();
    let point = terminal_footprint((4 * Q, 4 * Q), 2 * Q).unwrap();
    let tip = strip((4, 4), (6, 4), 2 * Q, 2 * Q).0;
    let disc = area2(&point) as f64 / (2.0 * Q as f64 * Q as f64);
    // A diagonal's normal has Q over the root of two on each axis. A regular
    // polygon of 32 sides fills 0.9936 of its circle.
    let normal = strip((0, 0), (1, 1), 2 * Q, 2 * Q).1;
    assert_eq!(normal, [(-741_455, 741_455), (741_455, -741_455)]);
    assert_eq!(point.len(), 32);
    assert!((disc / std::f64::consts::PI - 0.993_59).abs() < 1e-4);
    let cases = [
        (vec![strip((1, 1), (7, 1), Q / 125, Q / 125).0], 6.0 / 125.0),
        (vec![strip((1, 4), (7, 4), Q / 10, half).0], 6.0 * 0.3),
        (vec![strip((1, 1), (7, 7), half, Q).0], 6.0 * root * 0.75),
        (vec![across.clone(), across.clone()], 3.0 * root),
        (vec![across, back], 6.0 * root - 0.25),
        (vec![first, second, join], 3.0 - 0.25 / 8.0),
        (vec![free(5, 4)], 2.5),
        (vec![free(5, 4), free(1, 6)], 5.0 - 0.125),
        (vec![point.clone(), tip], 4.0 + disc / 2.0),
        (vec![bar(1, 3, 7, 4), bar(3, 1, 4, 7)], 11.0),
        (vec![bar(0, 0, 9, 9), point], 64.0),
    ];
    for (i, (shapes, area)) in cases.iter().enumerate() {
        let (found, slack) = covered(shapes);
        assert!((found - area).abs() <= slack, "{i}: {found} {area}");
    }
}

/// Only shapes over the pixel give it their discharge, at the far corner of
/// the largest image as at its origin.
#[test]
fn a_pixel_takes_the_strongest_shape_over_it() {
    for pixel in [0, crate::ImageQuality::MAX - 1] {
        let from = i64::from(pixel) * Q;
        let over = |width| rectangle(from, from, from + width, from + Q);
        let away = rectangle(9 * Q, 9 * Q, 10 * Q, 10 * Q);
        let shapes = [(over(Q / 2), 1_000), (over(Q / 4), 5_000), (away, 90_000)];
        for found in both(&shapes, (pixel, pixel), WORK) {
            let found = found.unwrap();
            assert_eq!((found.alpha, found.maximum_discharge), (32_768, 5_000));
        }
    }
}

/// A pixel under a fan of strips is cut into quarters, not simplified, and
/// refused when quarters of quarters are still crowded.
#[test]
fn crowded_pixels_are_divided_not_simplified() {
    let fan = |n: i64| {
        let ends = (1..n).map(|i| ((0, i * Q / n), (Q, i * 7 % n * Q / n)));
        let strips = ends.map(|(a, b)| strip_free(a, b, Q / 90, Q / 40).unwrap());
        both(
            &strips.map(|strip| (strip.0, 7)).collect::<Vec<_>>(),
            (0, 0),
            WORK,
        )
    };
    let [exact, divided] = fan(12).map(Result::unwrap);
    assert_eq!((exact.pieces, divided.pieces), (902, 110));
    assert_eq!((exact.alpha, divided.alpha), (12_827, 12_827));
    assert!(fan(14).iter().all(Result::is_err));
}

#[test]
fn oversized_geometry_and_work_are_refused() {
    let quarters = [0, 1, 2, 3].map(|i| rectangle(i * Q / 4, 0, (2 * i + 1) * Q / 8, Q));
    let quarters = quarters.map(|shape| (shape, 1));
    let limited = |limit| {
        let shapes = quarters.iter().map(|(shape, q)| (shape, *q));
        coverage_limited(shapes, 0, 0, limit, &mut WorkBudget::new(WORK))
    };
    assert_eq!(limited(4).unwrap().pieces, 4);
    let crowded = why(limited(3));
    assert_eq!(crowded, "channel union exceeds 4096 pieces per pixel");
    let unbounded = [0, 4_097].map(|limit| why(limited(limit)));
    assert_eq!(unbounded, ["invalid polygon union budget"; 2]);
    let spent = both(&quarters, (0, 0), 100).map(why);
    assert_eq!(spent, ["channel coverage work budget exhausted"; 2]);
    let one = |shape| both(&[(shape, 1)], (0, 0), WORK).map(why)[0].clone();
    assert_eq!(one(rectangle(0, 0, COORD_LIMIT, Q)), "accepted");
    let beyond = [(COORD_LIMIT + 1, Q), (Q, COORD_LIMIT + 1)];
    let beyond = beyond.map(|(x, y)| one(rectangle(0, 0, x, y)));
    assert_eq!(beyond, ["channel coordinate exceeds fixed-point bounds"; 2]);
    let corners = [128, 129].map(|n| one(vec![(0, 0); n]));
    assert_eq!(corners, ["accepted", "polygon exceeds 128 vertices"]);
    for pixel in [(32_768, 0), (0, 32_768)] {
        let [area, overview] = both(&[], pixel, WORK).map(why);
        assert_eq!(area, "pixel leaves the maximum area raster");
        assert_eq!(overview, "overview channel pixel exceeds supported axis");
    }
    let origin = (0, 0);
    assert!(strip(origin, (Q, Q / 2), Q, Q).is_err() && strip(origin, origin, Q, Q).is_err());
    assert!(strip_free(origin, origin, Q, Q).is_err() && strip(origin, (Q, 0), -1, Q).is_err());
    assert!(terminal_footprint(origin, 0).is_err());
    assert!(terminal_footprint((COORD_LIMIT, 0), Q).is_err());
}
