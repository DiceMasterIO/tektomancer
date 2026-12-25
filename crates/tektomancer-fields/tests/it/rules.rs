//! What must hold of any countryside.

use crate::whole;
use std::collections::{BTreeMap, BTreeSet};
use tektomancer_fields::compounds::{enumerate, CompoundKind};
use tektomancer_fields::fields::FieldKind;
use tektomancer_fields::geom::{Sq, SQUARE_M};
use tektomancer_fields::input::{LandUse, LandUseGrid, Road, RoadClass, TerrainSample};
use tektomancer_fields::linear::RoadNet;
use tektomancer_fields::partition::context::{Context, Ground, Style};
use tektomancer_fields::plan::{Cover, Plan};
use tektomancer_fields::synthetic;
use tektomancer_fields::window::{window_rect, MAX_SIDE};
use tektomancer_fields::{generate, FieldsError};
use tektomancer_tactical::layout::EdgeAxis;
use tektomancer_tactical::WallRole;

#[test]
fn enclosed_fields_are_walled_round_with_gates() {
    for s in synthetic::all() {
        let win = whole(&s);
        let (w, side) = (win.layout.width as usize, &win.sidecar);
        let walls: BTreeMap<_, _> = win
            .layout
            .walls
            .iter()
            .map(|e| ((e.axis, e.x, e.y), e.kind))
            .collect();
        let mut ungated: BTreeSet<&String> = side
            .fields
            .iter()
            .filter(|f| f.enclosed && f.complete)
            .map(|f| &f.id)
            .collect();
        let complete = ungated.clone();
        for (i, q) in side.squares.iter().enumerate() {
            let Some(id) = q.field.as_ref().filter(|id| complete.contains(id)) else {
                continue;
            };
            let (x, y) = ((i % w) as u32, (i / w) as u32);
            let sides = [
                (i + 1, (EdgeAxis::Vertical, x + 1, y)),
                (i - 1, (EdgeAxis::Vertical, x, y)),
                (i + w, (EdgeAxis::Horizontal, x, y + 1)),
                (i - w, (EdgeAxis::Horizontal, x, y)),
            ];
            for (j, edge) in sides {
                let next = &side.squares[j];
                if next.field.as_ref() == Some(id) || next.water_depth_ft > 0 {
                    continue;
                }
                let role = walls.get(&edge);
                assert!(role.is_some(), "{}: field {id} is open at {edge:?}", s.name);
                if role == Some(&WallRole::Gate) {
                    ungated.remove(id);
                }
            }
        }
        assert!(ungated.is_empty(), "{}: no gate in {ungated:?}", s.name);
    }
}

#[test]
fn farmsteads_and_mills_have_lanes_to_roads() {
    for name in ["orchard_farmstead", "hedge_country", "watermill"] {
        let s = synthetic::by_name(name).unwrap();
        let plan = Plan::build(&s.inputs(), window_rect(s.origin_m, s.w, s.h).unwrap(), 11);
        let mut checked = 0;
        for (c, lane) in plan.compounds.iter().zip(&plan.lanes) {
            let homely = matches!(c.kind, CompoundKind::Farmstead | CompoundKind::Mill);
            let Some(start) = c.lane_start.filter(|&q| homely && plan.in_window(q)) else {
                continue;
            };
            assert!(lane.is_some(), "{name}: {:?} has no lane", c.kind);
            let mut seen = BTreeSet::from([start]);
            let mut open = vec![start];
            let mut reached = false;
            while let Some(q) = open.pop() {
                reached |= matches!(plan.at(q), Cover::Road(_));
                for n in [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(x, y)| q.offset(x, y)) {
                    if matches!(plan.at(n), Cover::Lane | Cover::Road(_)) && seen.insert(n) {
                        open.push(n);
                    }
                }
            }
            assert!(reached, "{name}: {:?} lane meets no road", c.kind);
            checked += 1;
        }
        assert!(checked >= 1, "{name}");
    }
}

/// logic/12 §scene-sidecar: format 2, depth stated on owned and fringe
/// squares only, flags only when they hold, deep water swum.
#[test]
fn rules_are_scene_sidecar_format_2() {
    for s in synthetic::all() {
        let win = whole(&s);
        let r = &win.rules;
        assert_eq!((r.format_version, r.width, r.height), (2, s.w, s.h));
        for ((cell, own), fringe) in r.squares.iter().zip(&win.owned).zip(&win.fringe) {
            assert_eq!(cell.water_depth_ft.is_some(), *own || fringe.is_some());
            assert!(!(*own && fringe.is_some()), "{}: owned fringe", s.name);
            assert_ne!(cell.difficult, Some(false));
            assert_ne!(cell.blocks_movement, Some(false));
        }
        let json = serde_json::to_string(r).unwrap();
        // Furrow directions may return one bit off, so squares are not compared.
        let back = tektomancer_scene::RulesSidecar::from_json(&json).unwrap();
        assert_eq!(
            (back.edges, back.squares.len()),
            (r.edges.clone(), r.squares.len())
        );
        assert!(!serde_json::to_string(&win.sidecar)
            .unwrap()
            .contains("\"full\""));
    }
}

#[test]
fn compounds_keep_off_cores_and_roads() {
    let s = synthetic::orchard_farmstead();
    let win = window_rect(s.origin_m, s.w, s.h).unwrap();
    let free = Plan::build(&s.inputs(), win, 11);
    // A core touching one square removes the whole farmstead.
    let hit = *free.compounds[0].squares.keys().next().unwrap();
    let core = move |x: i64, y: i64| (x, y) == (hit.x, hit.y);
    let mut inputs = s.inputs();
    inputs.cores = Some(&core);
    let cored = Plan::build(&inputs, win, 11);
    assert_eq!(cored.compounds.len() + 1, free.compounds.len());

    let mut q = synthetic::quarry();
    let road = |class, a, b| Road {
        class,
        points: vec![a, b],
    };
    q.roads
        .push(road(RoadClass::Road, [1900.0, 2050.0], [2200.0, 2050.0]));
    q.roads
        .push(road(RoadClass::Track, [2250.0, 1850.0], [2250.0, 2100.0]));
    let net = RoadNet::new(&q.roads);
    let works: Vec<_> = enumerate(&q.inputs(), &net, 42, (19, 18, 24, 22))
        .into_iter()
        .filter(|c| matches!(c.kind, CompoundKind::Mine | CompoundKind::Quarry))
        .collect();
    assert_eq!(works.len(), 2, "both resource cells are still worked");
    for m in &works {
        assert!(m.squares.len() > 100, "{:?} keeps its works", m.kind);
        assert!(
            !m.squares.keys().any(|s| net.near(s.centre(), 0.0)),
            "{:?}",
            m.kind
        );
    }
}

#[test]
fn farm_buildings_have_rural_ids() {
    for (name, want) in [("orchard_farmstead", "farmhouse"), ("watermill", "mill")] {
        let rules = whole(&synthetic::by_name(name).unwrap()).rules;
        let mut found = BTreeSet::new();
        for ext in rules.squares.iter().filter_map(|c| c.ext.as_ref()) {
            if let Some(id) = ext.get("building").and_then(|v| v.as_str()) {
                assert!(
                    tektomancer_ids::BuildingId(id.parse().unwrap()).is_rural(),
                    "{name}: {id}"
                );
                found.extend(ext.get("building_function").and_then(|v| v.as_str()));
            }
        }
        assert!(found.contains(want), "{name}: {found:?}");
    }
}

/// Open strips count as complete when the window holds all of them.
#[test]
fn open_fields_inside_the_window_are_complete() {
    let side = whole(&synthetic::village_strips()).sidecar;
    let square_ha = side.square_m * side.square_m / 10_000.0;
    let mut complete = 0;
    for f in side.fields.iter().filter(|f| f.kind == FieldKind::Strips) {
        let here = side
            .squares
            .iter()
            .filter(|q| q.field.as_ref() == Some(&f.id))
            .count();
        assert_eq!(
            f.complete,
            (here as f64 * square_ha - f.hectares).abs() < 1e-9,
            "{}",
            f.id
        );
        complete += usize::from(f.complete);
    }
    assert!(complete > 0);
}

/// A lone 100 m cell or a diagonal pair of farmland is no cell-shaped parcel.
#[test]
fn a_lone_worked_cell_reads_as_wild() {
    let mut landuse = LandUseGrid::filled((0, 0), 40, 40, None).unwrap();
    for (cx, cy) in [
        (12, 12),
        (18, 12),
        (19, 13),
        (26, 26),
        (27, 26),
        (26, 27),
        (27, 27),
    ] {
        landuse.set(cx, cy, Some(LandUse::Arable));
    }
    let terrain = |_: f64, _: f64| TerrainSample {
        height_m: 20.0,
        water_depth_m: 0.0,
    };
    let ground = Ground {
        seed: 7,
        landuse: &landuse,
        terrain: &terrain,
        settlements: &[],
        rivers: &[],
        style: Style::of("human", 128),
    };
    // A 24-square region around a point given in cells.
    let class = |cx: f64, cy: f64| {
        let (x, y) = (cx * 64.0, cy * 64.0);
        let (a, b, c, d) = (x - 12.0, y - 12.0, x + 12.0, y + 12.0);
        let region = vec![vec![[a, b], [c, b], [c, d], [a, d]]];
        Context::new(&ground, &region, [x, y], 576.0).class
    };
    let got = [class(12.5, 12.5), class(18.5, 12.5), class(27.0, 27.0)];
    assert_eq!(got, [None, None, Some(LandUse::Arable)]);
}

#[test]
fn bad_windows_and_rasters_are_refused() {
    let at = |m: f64| [m, 0.0];
    assert!(window_rect(at(0.0), MAX_SIDE, 1).is_ok());
    for (origin, w, h) in [(at(0.0), 0, 1), (at(0.0), 1, 0), (at(0.0), MAX_SIDE + 1, 1)] {
        let got = window_rect(origin, w, h);
        assert!(
            matches!(got, Err(FieldsError::WindowSize { .. })),
            "{w}x{h}"
        );
    }
    for m in [f64::NAN, f64::INFINITY, 2e12 * SQUARE_M] {
        let s = synthetic::quarry();
        let got = generate(&s.inputs(), at(m), 8, 8, 1);
        assert!(matches!(got, Err(FieldsError::Origin(..))), "{m}");
    }
    let snapped = window_rect([SQUARE_M * 3.0, -0.1], 2, 2).unwrap();
    assert_eq!(snapped, (3, -1, 2, 2));
    assert_eq!(Sq::containing([-0.25, 63.9]), Sq::new(-1, 63));
    let huge = LandUseGrid::filled((0, 0), u32::MAX, u32::MAX, None);
    assert!(matches!(huge, Err(FieldsError::LandUseSize { .. })));
    assert_eq!(
        LandUseGrid::filled((0, 0), 4, 3, None).unwrap().cells.len(),
        12
    );
}
