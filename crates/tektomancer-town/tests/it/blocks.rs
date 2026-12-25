//! What must hold of any block (logic/10, logic/12 §scene-sidecar).

use crate::{around, every, market, LIB, PLANS};
use std::collections::{BTreeMap, BTreeSet};
use tektomancer_tactical::catalog::WallRole;
use tektomancer_tactical::layout::{AssetRef, EdgeAxis, TAG_PARTITION, TAG_PARTY};
use tektomancer_town::block::wfc::outdoor_vocab::{palette, ART_FREE, CLASSES};
use tektomancer_town::block::{self, fallback, ground, kits, TownBlock, Window};
use tektomancer_town::plan::grid::{Kind, Side, SquareRect};
use tektomancer_town::BuildingFunction as F;

/// Everything a block says inside `r`, keyed by global square.
fn inside(b: &TownBlock, r: SquareRect) -> BTreeSet<String> {
    let [ox, oy] = b.origin;
    let mut all = BTreeSet::new();
    for (i, sq) in b.layout.squares.iter().enumerate() {
        let (x, y) = (ox + i as i64 % b.window.w, oy + i as i64 / b.window.w);
        if r.contains(x, y) {
            all.insert(format!("{x},{y} {sq:?}"));
        }
    }
    for w in &b.layout.walls {
        let (x, y) = (ox + i64::from(w.x), oy + i64::from(w.y));
        // An edge on the far side of the rectangle belongs to it too.
        let (fx, fy) = match w.axis {
            EdgeAxis::Vertical => (r.x1 + 1, r.y1),
            EdgeAxis::Horizontal => (r.x1, r.y1 + 1),
        };
        if x >= r.x0 && y >= r.y0 && x < fx && y < fy {
            all.insert(format!("{:?} {x},{y} {:?} {}", w.axis, w.kind, w.kit));
        }
    }
    for p in &b.layout.placements {
        let (x, y) = (ox as f64 + f64::from(p.x), oy as f64 + f64::from(p.y));
        if r.contains(x.floor() as i64, y.floor() as i64) {
            all.insert(format!("{x},{y} {:?} {}", p.asset, p.rotation));
        }
    }
    all
}

/// Windows cut anywhere through chunks and buildings draw the same town.
#[test]
fn neighbouring_blocks_join_without_seams() {
    for p in PLANS.iter() {
        let big = market(p, 96);
        let full = block::generate(p, big).unwrap();
        for (dx, dy) in [(0, 0), (37, 0), (0, 29), (64, 64)] {
            let part = Window {
                x: big.x + dx,
                y: big.y + dy,
                w: 96 - dx,
                h: 96 - dy,
            };
            let part = if (dx, dy) == (0, 0) {
                Window {
                    w: 37,
                    h: 29,
                    ..part
                }
            } else {
                part
            };
            let r = SquareRect {
                x0: part.x,
                y0: part.y,
                x1: part.x + part.w,
                y1: part.y + part.h,
            };
            let (a, b) = (
                inside(&full, r),
                inside(&block::generate(p, part).unwrap(), r),
            );
            let diff: Vec<_> = a.symmetric_difference(&b).take(3).collect();
            assert!(diff.is_empty(), "{} at {dx},{dy}: {diff:?}", p.name);
        }
    }
}

#[test]
fn blocks_keep_plan_ids_and_street_doors() {
    for p in PLANS.iter() {
        let win = market(p, 96);
        let blk = block::generate(p, win).unwrap();
        let view = SquareRect {
            x0: win.x,
            y0: win.y,
            x1: win.x + 96,
            y1: win.y + 96,
        };
        let shown = p.buildings.iter().filter(|b| b.rect.overlaps(&view));
        let want: BTreeMap<_, _> = shown.map(|b| (b.id.0, (b.function, b.rect))).collect();
        let got: BTreeMap<_, _> = blk
            .buildings
            .iter()
            .map(|b| (b.id.0, (b.function, b.rect)))
            .collect();
        assert_eq!(got, want, "{}", p.name);
        for b in blk.buildings.iter().filter(|b| b.function.walled()) {
            let d = b.doors[0];
            let (x, y, axis) = match d.side {
                Side::North => (d.x, d.y, EdgeAxis::Horizontal),
                Side::South => (d.x, d.y + 1, EdgeAxis::Horizontal),
                Side::West => (d.x, d.y, EdgeAxis::Vertical),
                Side::East => (d.x + 1, d.y, EdgeAxis::Vertical),
            };
            let (x, y) = (x - win.x, y - win.y);
            let here = |w: &&tektomancer_tactical::layout::WallSegment| {
                (i64::from(w.x), i64::from(w.y), w.axis) == (x, y, axis)
            };
            if let Some(w) = blk.layout.walls.iter().find(here) {
                assert!(
                    matches!(w.kind, WallRole::Door | WallRole::Gate),
                    "{:?}",
                    b.id
                );
            }
        }
    }
}

#[test]
fn curtain_walls_have_gates_and_no_loose_ends() {
    for p in PLANS.iter() {
        let Some(wall) = &p.wall else { continue };
        for g in wall.gates.iter().filter(|g| g.street.is_some()) {
            let (x, y) = tektomancer_town::plan::square::square_of(g.point);
            let win = Window {
                x: x - 32,
                y: y - 32,
                w: 64,
                h: 64,
            };
            let blk = block::generate(p, win).unwrap();
            let mut ends: BTreeMap<(u32, u32), u32> = BTreeMap::new();
            let mut gates = 0;
            for s in blk.layout.walls.iter().filter(|s| s.kit == "city_wall") {
                let across = u32::from(s.axis == EdgeAxis::Horizontal);
                *ends.entry((s.x, s.y)).or_default() += 1;
                *ends.entry((s.x + across, s.y + 1 - across)).or_default() += 1;
                gates += u32::from(s.kind == WallRole::Gate);
            }
            assert!(gates >= 2, "{}: {gates} gate pieces", p.name);
            for (&(x, y), &n) in &ends {
                let border = x == 0 || y == 0 || x == 64 || y == 64;
                assert!(border || n >= 2, "{}: loose end at {x},{y}", p.name);
            }
        }
    }
}

#[test]
fn party_walls_and_partitions_are_told_apart() {
    for p in [&PLANS[0], &PLANS[2]] {
        let blk = block::generate(p, market(p, 96)).unwrap();
        let at = |x, y| {
            p.buildings
                .iter()
                .find(|b| b.function.walled() && b.rect.contains(x, y))
        };
        let (mut party, mut partition) = (0, 0);
        for w in &blk.layout.walls {
            let (x, y) = (
                blk.origin[0] + i64::from(w.x),
                blk.origin[1] + i64::from(w.y),
            );
            let (a, b) = match w.axis {
                EdgeAxis::Horizontal => (at(x, y - 1), at(x, y)),
                EdgeAxis::Vertical => (at(x - 1, y), at(x, y)),
            };
            let tags = (w.has_tag(TAG_PARTITION), w.has_tag(TAG_PARTY));
            let want = match (a, b) {
                (Some(a), Some(b)) => (a.id == b.id, a.id != b.id),
                _ => (false, false),
            };
            assert_eq!(tags, want, "{}: {x},{y} {:?}", p.name, w.axis);
            partition += usize::from(want.0);
            party += usize::from(want.1);
        }
        assert!(
            party > 10 && partition > 10,
            "{}: {party} {partition}",
            p.name
        );
    }
}

/// logic/10 §building-materials: great masonry buildings are divided in
/// their own stone.
#[test]
fn great_masonry_buildings_have_masonry_partitions() {
    let mut seen = 0;
    for f in [F::Manor, F::Library, F::Keep, F::Temple, F::School] {
        for (p, r) in every(f) {
            let b = p.buildings.iter().find(|b| b.rect == r).unwrap();
            let look = kits::look(p, b);
            if !look.material.is_stone() {
                continue;
            }
            assert_eq!(look.partition, look.shell, "{} {f:?}", p.name);
            let blk = around(p, r, 1);
            for w in blk.layout.walls.iter().filter(|w| w.is_partition()) {
                let (x, y) = (
                    blk.origin[0] + i64::from(w.x),
                    blk.origin[1] + i64::from(w.y),
                );
                let within = match w.axis {
                    EdgeAxis::Horizontal => r.contains(x, y) && y > r.y0,
                    EdgeAxis::Vertical => r.contains(x, y) && x > r.x0,
                };
                if within {
                    assert_eq!(w.kit, look.shell, "{} {f:?}", p.name);
                    seen += 1;
                }
            }
        }
    }
    assert!(seen > 0);
}

/// logic/12 §scene-sidecar: format 2, stated on owned squares, with
/// building ids, and it yields a scene.
#[test]
fn town_rules_are_scene_sidecar_format_2() {
    for p in PLANS.iter() {
        let win = market(p, 32);
        let blk = block::generate(p, win).unwrap();
        assert_eq!(blk.layout.origin, Some([win.x, win.y]));
        let r = blk.to_rules();
        assert_eq!((r.format_version, r.width, r.height), (2, 32, 32));
        for (cell, own) in r.squares.iter().zip(&blk.owned) {
            assert_eq!(cell.deck.is_some(), *own);
        }
        let housed = |c: &tektomancer_scene::RulesCell| {
            c.ext.as_ref().is_some_and(|e| e.contains_key("building"))
        };
        assert!(r.squares.iter().any(housed), "{}", p.name);
        let resolved = fallback::resolve(&blk, &LIB, p.seed);
        tektomancer_scene::build_scene(&resolved.layout, &LIB, p.seed, Some(&r)).unwrap();
    }
}

/// A dock is an owned deck over water that keeps the map's depth; its boats
/// lie on open water, never ashore, on a deck or on one another.
#[test]
fn docks_are_owned_decks_with_boats_on_water() {
    let decks: Vec<_> = every(F::Dock).collect();
    let mut boats = 0;
    for &(p, r) in &decks {
        let blk = around(p, r, 10);
        let (win, rules) = (blk.window, blk.to_rules());
        for y in r.y0..r.y1 {
            for x in r.x0..r.x1 {
                let i = usize::try_from((y - win.y) * win.w + x - win.x).unwrap();
                let c = &rules.squares[i];
                assert_eq!(
                    (blk.owned[i], c.deck, c.water_depth_ft),
                    (true, Some(true), None)
                );
                assert!(c.ext.as_ref().unwrap().contains_key("building"));
            }
        }
        let mut taken = BTreeSet::new();
        for pl in &blk.layout.placements {
            let AssetRef::Id(id) = &pl.asset else {
                continue;
            };
            let (w, h) = match id.as_str() {
                "prop.rowboat" => (1, 2),
                "prop.sailboat" => (2, 4),
                _ => continue,
            };
            let (w, h) = if pl.rotation % 180 == 90 {
                (h, w)
            } else {
                (w, h)
            };
            let corner = |at: f32, n: i64| (f64::from(at) - n as f64 / 2.0).round() as i64;
            let (x0, y0) = (win.x + corner(pl.x, w), win.y + corner(pl.y, h));
            for y in y0..y0 + h {
                for x in x0..x0 + w {
                    assert_eq!(ground::kind(p, x, y), Kind::Water, "{id} ashore at {x},{y}");
                    assert!(!decks
                        .iter()
                        .any(|d| d.0.name == p.name && d.1.contains(x, y)));
                    assert!(taken.insert((x, y)), "boats overlap at {x},{y}");
                }
            }
            let by = x0 <= r.x1 + 1 && x0 + w >= r.x0 - 1 && y0 <= r.y1 + 1 && y0 + h >= r.y0 - 1;
            boats += usize::from(by);
        }
    }
    assert!(
        !decks.is_empty() && boats >= 2 * decks.len(),
        "{boats} boats"
    );
}

/// A missing asset would be a 422 from the server; art-free ids would force
/// a fallback on every library.
#[test]
fn outdoor_props_exist_and_art_free_stay_out() {
    for &class in &CLASSES {
        for &(id, _) in palette(class) {
            let drawn = id != "ground" && id != "loop" && !ART_FREE.contains(&id);
            assert!(
                !drawn || LIB.catalog.assets.iter().any(|a| a.id == id),
                "{id}"
            );
        }
    }
    for p in PLANS.iter() {
        let json = block::generate(p, market(p, 128))
            .unwrap()
            .to_json()
            .unwrap();
        assert!(!ART_FREE.iter().any(|id| json.contains(id)), "{}", p.name);
    }
}
