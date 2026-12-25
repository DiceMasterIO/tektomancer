//! What must hold of any way (logic/11, logic/12 §scene-sidecar).

use crate::{bridge, climb, flat, lake, raster_river, road, sea, wet, wide_river, Ground, Scene};
use tektomancer_tactical::TacticalLayout;
use tektomancer_ways::sidecar::{EdgeRole, Feature};
use tektomancer_ways::{
    apply_ways, Crossing, CrossingKind, Road, RoadClass, Sidecar, WaysError, WaysOutput, SQUARE_M,
};

/// Every square of a window with its column and row.
fn squares<'a>(
    l: &'a TacticalLayout,
    out: &'a WaysOutput,
) -> impl Iterator<Item = (i64, i64, &'a tektomancer_tactical::layout::Square, Feature)> {
    let w = i64::from(l.width);
    l.squares
        .iter()
        .zip(&out.sidecar.squares)
        .enumerate()
        .map(move |(i, (sq, r))| (i as i64 % w, i as i64 / w, sq, r.feature))
}

#[test]
fn a_bridge_decks_its_water_from_bank_to_bank() {
    let (l, out) = bridge().draw((0, 0), 64, 48);
    let s = &out.sidecar;
    let deck = |y| {
        (0..64)
            .filter(|&x| s.at(x, y).unwrap().deck)
            .collect::<Vec<u32>>()
    };
    let rows: Vec<u32> = (0..48)
        .filter(|&y| (0..64).any(|x| s.at(x, y).unwrap().feature == Feature::Bridge))
        .collect();
    assert_eq!(rows.len(), 4);
    let depth = |x: u32, y: u32| l.square(x.into(), y.into()).water_depth_ft;
    for &y in &rows {
        let d = deck(y);
        let (x0, x1) = (d[0], d[d.len() - 1]);
        assert_eq!(d, (x0..=x1).collect::<Vec<_>>());
        assert!(f64::from(x1 - x0 + 1) >= 20.0 / SQUARE_M - 1.0);
        assert_eq!(
            (depth(x0 - 1, y), depth(x1 + 1, y)),
            (0, 0),
            "dry beyond the deck"
        );
        for x in [x0 - 2, x0 - 1, x1 + 1, x1 + 2] {
            assert_eq!(s.at(x, y).unwrap().feature, Feature::Abutment);
        }
        let mid = u32::midpoint(x0, x1);
        assert!(depth(mid, y) >= 5, "water runs on beneath");
        let level = s.at(mid, y).unwrap().deck_elevation_ft.unwrap();
        assert!(level >= l.square((x0 - 1).into(), y.into()).elevation_ft);
    }
    let parapets: Vec<_> = s
        .edges
        .iter()
        .filter(|e| e.role == EdgeRole::Parapet)
        .collect();
    assert!(parapets
        .iter()
        .all(|e| e.blocks_movement && !e.blocks_sight));
    let mut sides: Vec<u32> = parapets.iter().map(|e| e.y).collect();
    sides.sort_unstable();
    sides.dedup();
    assert_eq!(sides, [rows[0], rows[3] + 1]);
    assert_eq!(out.report.junctions, 1);
}

/// Both shores' windows lay the same ferry over the whole strait, and a
/// sound too wide to rope still has a boat.
#[test]
fn sea_ferries_span_the_water() {
    let spans = [0, 224].map(|gx| {
        let (_, out) = sea(false).draw((gx, 0), 128, 64);
        let c = &out.report.crossings[0];
        (c.water_squares, c.span_squares)
    });
    assert!(spans[0].0 >= 190 && spans[0] == spans[1], "{spans:?}");
    let (l, _) = sea(true).draw((0, 0), 128, 64);
    let has = |id| {
        l.placements
            .iter()
            .any(|p| format!("{:?}", p.asset).contains(id))
    };
    assert!(has("ferry_boat") && !has("ferry_rope"));
    let (_, out) = wide_river().draw((0, 0), 128, 64);
    assert!(out.report.crossings[0].water_squares >= 160);
}

/// Review 3.5-7: a ford never fills in water deep enough to swim.
#[test]
fn a_ford_keeps_swimming_depth() {
    let mut s = wet();
    s.crossings.clear();
    s.roads[0] = road(3, RoadClass::Track, 90, &[[50, -300], [52, 100], [55, 500]]);
    // 6 ft of river in the west half, 3 ft in the east.
    s.standing = |x, y| match raster_river(x, y) {
        true if x < 64 => 6,
        true => 3,
        false => 0,
    };
    let (l, out) = s.draw((0, 0), 160, 160);
    let (mut deep, mut shallow) = (0, 0);
    for (x, y, sq, f) in squares(&l, &out) {
        if f != Feature::Ford {
            continue;
        }
        let d = sq.water_depth_ft;
        if x < 64 {
            deep += 1;
            assert!(d >= 5, "{x},{y}: {d} ft");
        } else {
            shallow += 1;
            assert!((1..=2).contains(&d), "{x},{y}: {d} ft");
        }
    }
    assert!(deep > 0 && shallow > 0);
}

#[test]
fn rasterised_water_is_crossed_only_by_deck_or_ford() {
    let (l, out) = wet().draw((0, 0), 160, 160);
    for (x, y, _, f) in squares(&l, &out) {
        let carried = matches!(f, Feature::Bridge | Feature::Ford);
        if raster_river(x, y) {
            let bare = matches!(f, Feature::None | Feature::Bank | Feature::GravelBar);
            assert!(carried || bare, "{f:?} on the river at {x},{y}");
        } else {
            assert!(!carried, "{f:?} on dry land at {x},{y}");
        }
    }
    let c = out.report.crossings.iter().find(|c| c.id == 1).unwrap();
    // The bridge is square to the 6.4-square river, two abutments each end.
    assert_eq!(
        (c.axis, c.span_squares),
        ("north_south", c.water_squares + 4)
    );
    assert!(c.water_squares <= 9, "{c:?}");
    assert!(out
        .report
        .crossings
        .iter()
        .any(|c| c.kind == CrossingKind::Ford));
    assert!(out.report.orphans.is_empty());
}

#[test]
fn road_width_follows_the_class() {
    for (class, wealth, width) in [
        (RoadClass::Highway, 128, 5),
        (RoadClass::Road, 128, 4),
        (RoadClass::Road, 20, 4),
        (RoadClass::Track, 128, 2),
        (RoadClass::Footpath, 128, 1),
    ] {
        for y in [30, 31, 37] {
            let s = Scene::new(vec![road(1, class, wealth, &[[-500, y], [600, y]])]);
            let (l, out) = s.draw((0, 0), 64, 48);
            let got = squares(&l, &out)
                .filter(|q| q.0 == 20 && matches!(q.3, Feature::Road | Feature::Ruts))
                .count();
            assert_eq!(got, width, "{class:?} {wealth} at y = {y}");
        }
    }
}

#[test]
fn switchbacks_hold_the_grade_without_elevation_jumps() {
    let (l, out) = climb().draw((0, 0), 64, 64);
    assert!(out.report.switchbacks > 0);
    assert_eq!(out.report.over_grade, 0);
    let paved = |x, y| {
        out.sidecar
            .at(x, y)
            .is_some_and(|r| r.feature == Feature::Road)
    };
    let high = |x: u32, y: u32| l.square(x.into(), y.into()).elevation_ft;
    for y in 0..63 {
        for x in 0..63 {
            for (a, b) in [(x + 1, y), (x, y + 1)] {
                if paved(x, y) && paved(a, b) {
                    let step = (high(a, b) - high(x, y)).abs();
                    assert!(step == 0 || step == 5, "{step} ft at {x},{y}");
                }
            }
        }
    }
}

#[test]
fn standing_water_is_never_paved_or_spread() {
    for ferried in [false, true] {
        let scene = lake(ferried);
        let (l, out) = scene.draw((0, 0), 64, 64);
        for (x, y, sq, f) in squares(&l, &out) {
            if (scene.standing)(x, y) > 0 {
                assert_eq!((sq.water_depth_ft, sq.ground.as_str()), (8, "water_deep"));
                assert_ne!(f, Feature::Road, "{x},{y} paved");
            } else {
                assert_eq!(sq.water_depth_ft, 0, "{x},{y} became water");
            }
        }
    }
}

/// logic/12 §scene-sidecar: format 2, flags stated only when they hold.
#[test]
fn ways_rules_are_scene_sidecar_format_2() {
    let (l, out) = bridge().draw((0, 0), 64, 64);
    assert_eq!(l.origin, Some([0, 0]));
    let r = &out.rules;
    assert_eq!((r.format_version, r.squares.len()), (2, 64 * 64));
    for c in r.squares.iter().filter(|c| c.ext.is_some()) {
        assert_ne!(c.blocks_sight, Some(false));
        assert_ne!(c.blocks_movement, Some(false));
        assert_ne!(c.difficult, Some(false));
        assert_ne!(c.cover, Some(tektomancer_scene::CoverLevel::None));
    }
    let ext = r
        .squares
        .iter()
        .find(|c| c.deck == Some(true))
        .unwrap()
        .ext
        .as_ref()
        .unwrap();
    assert_eq!(ext["feature"], "bridge");
    assert!(ext.contains_key("deck_elevation_ft") && ext.contains_key("road_class"));
    let json = serde_json::to_string(r).unwrap();
    assert_eq!(
        tektomancer_scene::RulesSidecar::from_json(&json).unwrap(),
        *r
    );
    let side: Sidecar = serde_json::from_str(&out.sidecar.to_json().unwrap()).unwrap();
    assert_eq!(side, out.sidecar);
    for (q, s) in l.squares.iter().zip(&out.sidecar.squares) {
        assert_eq!(
            (q.water_depth_ft, q.elevation_ft % 5),
            (s.water_depth_ft, 0)
        );
        let wades = (1..5).contains(&q.water_depth_ft) && !s.deck;
        assert!(!(wades && !s.difficult) && !(s.deck && s.difficult));
    }
}

#[test]
fn a_toll_house_keeps_one_building_id() {
    for id in [1, (1 << 30) | 1, (1 << 31) | 1, (1 << 40) + 3] {
        let mut s = bridge();
        s.crossings[0].id = id;
        let ids = |at| {
            let (_, out) = s.draw(at, 64, 64);
            assert_eq!(out.report.houses, [(id.to_string(), "toll_house")]);
            let ext = out.rules.squares.iter().filter_map(|c| c.ext.as_ref());
            let houses = ext.filter_map(|e| e.get("building")?.as_str().map(str::to_owned));
            houses.collect::<std::collections::BTreeSet<_>>()
        };
        let here = ids((0, 0));
        assert_eq!(here.len(), 1, "{id}");
        assert!(tektomancer_ids::BuildingId(here.first().unwrap().parse().unwrap()).is_rural());
        assert!(ids((-8, -8)).is_superset(&here));
    }
}

#[test]
fn bad_windows_and_crossings_are_refused() {
    let ground = Ground {
        height: flat,
        channels: Vec::new(),
        raster: None,
        open: None,
        wet: false,
    };
    let roads = [road(1, RoadClass::Road, 90, &[[-500, 37], [600, 37]])];
    let apply = |origin: f64, crossings: &[Crossing], l: &mut TacticalLayout| {
        apply_ways(l, [origin, 0.0], &roads, crossings, &ground, 1).map(|_| ())
    };
    let new = || TacticalLayout::new("t", 16, 16, "grass");
    let off = apply(1.0, &[], &mut new());
    assert!(
        matches!(off, Err(WaysError::UnalignedOrigin { .. })),
        "{off:?}"
    );
    // Far enough that square arithmetic in i64 would saturate.
    assert!(apply(1.6e19 * SQUARE_M, &[], &mut new()).is_err());
    let huge = bridge()
        .crossing(CrossingKind::Ferry, [50, 37], u32::MAX)
        .crossings;
    let wide = apply(0.0, &huge, &mut new());
    assert!(matches!(wide, Err(WaysError::Limit(_))), "{wide:?}");
    let mut broken = new();
    broken.squares.pop();
    assert!(matches!(
        apply(0.0, &[], &mut broken),
        Err(WaysError::BadLayout(_))
    ));
}

#[test]
fn settle_records_are_read_with_string_ids() {
    use RoadClass::{Footpath, Highway, None, Road as Plain, Track};
    assert_eq!(
        [None, Track, Plain, Highway, Footpath].map(RoadClass::code),
        [0, 1, 2, 3, 4]
    );
    let road = |json: &str| serde_json::from_str::<Road>(json).unwrap();
    let r = road(r#"{"id":"4294967296","class":"footpath","segments":[[[0,0],[5,5]]]}"#);
    assert_eq!((r.id, r.class, r.wealth), (1 << 32, Footpath, 128));
    let r = road(r#"{"id":7,"class":"highway","from":"3","segments":[]}"#);
    assert_eq!(serde_json::to_value(&r).unwrap()["id"], "7");
    let c: Crossing = serde_json::from_str(
        r#"{"id":9007199254740993,"kind":"ford","x_m":1,"y_m":2,"width_m":8,"road_class":"track"}"#,
    )
    .unwrap();
    assert_eq!((c.kind, c.road_class), (CrossingKind::Ford, Track));
    assert_eq!(serde_json::to_value(&c).unwrap()["id"], "9007199254740993");
}
