//! What must hold of any composed map, whatever the digests say.

use crate::{cell, cells, ext, layer, library, scene, world, Cell};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use tektomancer_blocks::society::town::reaches;
use tektomancer_blocks::society::Bbox;
use tektomancer_blocks::{Overlays, Owner};
use tektomancer_scene::squares::{covered, resolve_all};
use tektomancer_scene::{Movement, Obscurement};
use tektomancer_settle::model::{Settlement, Tier};
use tektomancer_tactical::catalog::Layer;
use tektomancer_tactical::layout::{AssetRef, EdgeAxis, WallSegment, TAG_PARTITION, TAG_PARTY};
use tektomancer_town::plan::grid::Kind;
use tektomancer_town::{BuildingFunction, TownPlan};

/// Whatever the catalogue says blocks movement or sight does so in the scene,
/// and movement already in the rules (logic/12 §scene-sidecar, review 3.4-1).
#[test]
fn every_blocker_blocks() {
    let (mut solid, mut opaque) = (0, 0);
    let maps = cells().iter().flat_map(|c| [&c.map, &c.bare]);
    for map in maps {
        let (scene, rules) = (scene(map), &map.rules.squares);
        let mut placed = resolve_all(&map.layout, library(), world().blocks.seed()).unwrap();
        placed.retain(|p| !matches!(p.asset.layer, Layer::Canopy | Layer::Floor));
        for p in &placed {
            let (stops, hides) = (p.asset.blocks_movement, p.asset.blocks_sight);
            for (x, y) in covered(p.rect, 64, 64) {
                let i = (y * 64 + x) as usize;
                let closed = scene.movement.0[i] == Movement::Impassable;
                let closed = closed && rules[i].blocks_movement == Some(true);
                let hidden = scene.obscured.0[i] == Obscurement::Heavy;
                let at = format!("{}: {} at {x},{y}", map.layout.name, p.asset.id);
                assert!((closed || !stops) && (hidden || !hides), "{at}");
                solid += u32::from(stops);
                opaque += u32::from(hides);
            }
        }
    }
    assert!(solid > 1_000 && opaque > 100, "{solid} {opaque}");
}

/// Water stays under whatever claims it, but for made ground: a town builds
/// over a foot of it, a road over two (review 3.5-14). A ford keeps water too
/// deep to wade (review 3.5-7).
#[test]
fn no_claim_dries_the_water() {
    let (mut fords, mut decks) = (0, 0);
    for c in cells() {
        for (i, owner) in c.map.owners.iter().enumerate() {
            let [before, after] = [&c.bare, &c.map].map(|m| m.layout.squares[i].water_depth_ft);
            let made = match owner {
                Owner::Town => 1,
                Owner::Ways => 2,
                _ => 0,
            };
            let rule = &c.map.rules.squares[i];
            let deck = rule.deck == Some(true);
            let ford = ext(rule, "feature") == Some("ford");
            let kept = before <= made || after > 0 || deck;
            let deep = !ford || before < 5 || after >= 5;
            let at = (c.name, i, owner);
            assert!(kept && deep, "{at:?}: {before} ft became {after}");
            fords += u32::from(ford);
            decks += u32::from(deck);
        }
    }
    assert!(fords > 0 && decks > 0, "{fords} {decks}");
}

/// The squares beside an edge, inside the cell.
fn sides(axis: EdgeAxis, x: u32, y: u32) -> Vec<usize> {
    let before = match axis {
        EdgeAxis::Vertical => x.checked_sub(1).map(|x| (x, y)),
        EdgeAxis::Horizontal => y.checked_sub(1).map(|y| (x, y)),
    };
    let both = before.into_iter().chain([(x, y)]);
    let inside = both.filter(|&(x, y)| x < 64 && y < 64);
    inside.map(|(x, y)| (y * 64 + x) as usize).collect()
}

/// An edge has one wall. Inside a town's ground and at any building only the
/// town's own walls stand, so no fence cuts through a house; a partition has
/// one building on both sides, a party wall two.
#[test]
fn towns_have_only_their_own_walls() {
    let mut shared = [0; 2];
    for c in cells() {
        let Some(town) = layer(c, |s, ctx| s.town(ctx)) else {
            continue;
        };
        let key = |w: &WallSegment| (w.x, w.y, w.axis);
        let own: BTreeMap<_, _> = town.layout.walls.iter().map(|w| (key(w), &w.kit)).collect();
        let edges: BTreeSet<_> = c.map.layout.walls.iter().map(key).collect();
        assert_eq!(edges.len(), c.map.layout.walls.len(), "{}", c.name);
        // Farmhouses are the fields', in their own ground.
        let ours = |i: &usize| matches!(c.map.owners[*i], Owner::Town | Owner::Croft);
        let house = |i: &usize| ext(&c.map.rules.squares[*i], "building").filter(|_| ours(i));
        for wall in &c.map.layout.walls {
            let (at, beside) = (c.name, sides(wall.axis, wall.x, wall.y));
            let inside = beside.len() == 2 && beside.iter().all(ours);
            if inside || beside.iter().any(|i| house(i).is_some()) {
                assert_eq!(own.get(&key(wall)), Some(&&wall.kit), "{at}: {wall:?}");
            }
            let kinds = [TAG_PARTITION, TAG_PARTY].map(|tag| wall.has_tag(tag));
            if let ([a, b], true) = (&beside[..], kinds != [false; 2] && ours(&beside[0])) {
                let (a, b) = (house(a), house(b));
                assert!(a.is_some() && b.is_some(), "{at}: {wall:?}");
                assert_eq!(a == b, kinds[0], "{at}: {wall:?}");
                shared[usize::from(kinds[1])] += 1;
            }
        }
    }
    assert!(!shared.contains(&0), "{shared:?}");
}

/// The town plans that reach a cell, with their settlements.
fn plans(c: &Cell) -> Vec<(u64, Arc<Option<TownPlan>>)> {
    let people = &world().people;
    let (x, y) = (c.at.0 as f64 * 100.0, c.at.1 as f64 * 100.0);
    let here = Bbox::of([[x, y], [x + 100.0, y + 100.0]]);
    let towns = people.files.settlements.settlements.iter();
    let near = towns.filter(|s| reaches(s, &here, 0.0)).map(|s| s.id.get());
    near.map(|id| (id, people.plan(id).unwrap())).collect()
}

/// Every square of a planned building is the town's and named for it, and a
/// house stands on one level; docks and bridges are decks over the water; a
/// wall-walk is 20 ft up (logic/10 §town-clip, review 3.5-2 to 3.5-4).
#[test]
fn town_plans_survive_composition() {
    let (mut houses, mut docks, mut walks, mut spans) = (0, 0, 0, 0);
    for c in cells() {
        let index = |x: i64, y: i64| {
            let (x, y) = (x - c.at.0 * 64, y - c.at.1 * 64);
            let inside = (0..64).contains(&x) && (0..64).contains(&y);
            inside.then(|| usize::try_from(y * 64 + x).unwrap())
        };
        let level = |i: usize| c.map.layout.squares[i].elevation_ft;
        for (town, plan) in plans(c) {
            let Some(plan) = plan.as_ref() else { continue };
            for b in &plan.buildings {
                let dock = b.function == BuildingFunction::Dock;
                let area = (b.rect.y0..b.rect.y1).flat_map(|y| {
                    let row = (b.rect.x0..b.rect.x1).map(move |x| (x, y));
                    row.filter_map(|(x, y)| index(x, y))
                });
                let area: Vec<_> = area.filter(|_| dock || b.function.walled()).collect();
                for &i in &area {
                    let rule = &c.map.rules.squares[i];
                    let named = ["settlement", "building"].map(|key| ext(rule, key));
                    let expected = [town.to_string(), b.id.0.to_string()];
                    assert_eq!(named, [0, 1].map(|k| Some(&*expected[k])), "{} {i}", c.name);
                    let claim = (c.map.owners[i], rule.deck == Some(true));
                    assert_eq!(claim, (Owner::Town, dock), "{} {i}", c.name);
                }
                let flat = area.iter().all(|&i| level(i) == level(area[0]));
                assert!(dock || flat, "{}: {b:?}", c.name);
                houses += usize::from(!dock && !area.is_empty());
                docks += usize::from(dock && !area.is_empty());
            }
            let grid = &plan.grid;
            for k in 0..grid.kind.len() {
                let (i, j) = grid.ij(k);
                let Some(i) = index(grid.gx0 + i, grid.gy0 + j) else {
                    continue;
                };
                let ours = c.map.owners[i] == Owner::Town;
                if grid.kind[k] == Kind::Wall && ours {
                    let ground = c.bare.layout.squares[i].elevation_ft;
                    assert_eq!(level(i), ground + 20, "{} {i}", c.name);
                    walks += 1;
                }
                if grid.kind[k] == Kind::Bridge {
                    let deck = c.map.rules.squares[i].deck == Some(true);
                    let wet = c.map.layout.squares[i].water_depth_ft > 0;
                    assert!(deck && wet, "{} {i}: a bridge on land", c.name);
                    spans += 1;
                }
            }
        }
    }
    let seen = houses > 50 && docks > 0 && walks > 0 && spans > 20;
    assert!(seen, "{houses} {docks} {walks} {spans}");
}

/// A plan knows its town's history, which decides between stone and timber
/// (logic/10 §building-materials): the great fires, and whether at least half
/// of its years were golden. Nenmak burnt once, Svaiyimoth stayed rich in 7
/// of 13 samples and Svinidgor did neither.
#[test]
fn plans_know_their_towns_history() {
    let known = [5, 3, 6].map(|town| {
        let plan = world().people.plan(town).unwrap();
        let fabric = &Option::as_ref(&plan).unwrap().fabric;
        (fabric.fires, fabric.golden_age)
    });
    assert_eq!(known, [(1, false), (0, true), (0, false)]);
}

/// A square the roads pave is road, or the town's street or house (review
/// 3.5-6), and their posts, reeds and milestones stand wherever no field or
/// town took the ground (review 3.5-11).
#[test]
fn roads_keep_their_ground_and_dressing() {
    let (mut paved, mut dressed) = (0, 0);
    for c in cells() {
        let Some(ways) = layer(c, |s, ctx| s.ways(ctx)) else {
            continue;
        };
        for (owner, rule) in c.map.owners.iter().zip(&ways.rules.squares) {
            if matches!(ext(rule, "feature"), Some("road" | "ruts")) {
                assert!(matches!(owner, Owner::Ways | Owner::Town), "{}", c.name);
                paved += 1;
            }
        }
        let kinds = ["prop.marker_post", "veg.reeds", "prop.milestone"];
        let kinds = kinds.map(|id| AssetRef::Id(id.into()));
        let inside = |v: f32| (0.0..64.0).contains(&v);
        for p in &ways.layout.placements {
            if !(kinds.contains(&p.asset) && inside(p.x) && inside(p.y)) {
                continue;
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let owner = c.map.owners[p.y as usize * 64 + p.x as usize];
            if !matches!(owner, Owner::Town | Owner::Fields | Owner::Croft) {
                let near = |a: f32, b: f32| (a - b).abs() < 0.02;
                let mut kept = c.map.layout.placements.iter();
                let kept = kept.any(|q| q.asset == p.asset && near(q.x, p.x) && near(q.y, p.y));
                assert!(kept, "{}: {p:?}", c.name);
                dressed += 1;
            }
        }
    }
    assert!(paved > 500 && dressed > 0, "{paved} {dressed}");
}

/// Roads cross the river where the map draws it: decks and fords stand in
/// water, and nothing else of a road does.
#[test]
fn roads_meet_water_only_at_crossings() {
    let mut met = [0; 3];
    for c in cells() {
        let squares = c.map.layout.squares.iter().zip(&c.map.rules.squares);
        for (i, (square, rule)) in squares.enumerate() {
            let kind = match ext(rule, "feature") {
                Some("road" | "ruts" | "verge" | "shoulder" | "abutment") => 0,
                Some("ford") => 1,
                Some("bridge") => 2,
                _ => continue,
            };
            let found = (square.water_depth_ft > 0, rule.deck == Some(true));
            assert_eq!(found, (kind > 0, kind == 2), "{} {i}: {rule:?}", c.name);
            met[kind] += 1;
        }
    }
    assert!(met[0] > 1_000 && met[1] > 10 && met[2] > 10, "{met:?}");
}

/// A bridge's deck stands at the level of its banks, and the scene walks on
/// it (review 3.6-6). A ferry has a landing and a boat, and its rope spans
/// the water or, where that is too wide, is not there (review 3.5-9).
#[test]
fn crossings_can_be_used() {
    let mut ends = 0;
    for name in ["bridge", "town bridge", "mill"] {
        let map = &cell(name).map;
        let (rules, scene) = (&map.rules.squares, scene(map));
        let closed = map.rules.edges.iter().filter(|e| e.blocks_movement);
        let closed: BTreeSet<_> = closed.map(|e| sides(e.axis, e.x, e.y)).collect();
        let deck = |i: usize| {
            let level = rules[i].ext.as_ref()?.get("deck_elevation_ft")?.as_i64()?;
            (ext(&rules[i], "feature") == Some("bridge")).then_some(level)
        };
        for (i, j) in (0..64 * 64).flat_map(|i| [(i, i + 1), (i, i + 64)]) {
            let level = deck(i).unwrap_or(scene.elevation_ft.0[i].into());
            assert_eq!(i64::from(scene.elevation_ft.0[i]), level, "{name} {i}");
            let next = j < 64 * 64 && (j == i + 64 || j % 64 > 0);
            if !next || closed.contains(&vec![i, j]) {
                continue;
            }
            for (deck, bank) in [(deck(i), j), (deck(j), i)] {
                let ground = &map.layout.squares[bank];
                let dry = ground.water_depth_ft == 0 && rules[bank].deck != Some(true);
                for level in deck.into_iter().filter(|_| dry) {
                    let step = (level - i64::from(ground.elevation_ft)).abs();
                    assert!(step < 10, "{name}: {step} ft between {i} and {j}");
                    ends += 1;
                }
            }
        }
    }
    assert!(ends > 0);
    for (name, roped) in [("sea ferry", true), ("lake ferry", false)] {
        let map = &cell(name).map;
        let mut features = map.rules.squares.iter().map(|r| ext(r, "feature"));
        assert!(features.any(|f| f == Some("landing")), "{name}");
        let [boats, rope] = ["prop.ferry_boat", "prop.ferry_rope"].map(|id| {
            let placed = map.layout.placements.iter();
            let found = placed.filter(|p| p.asset == AssetRef::Id(id.into()));
            found.count()
        });
        let spans = if roped { rope >= 8 } else { rope == 0 };
        assert!(boats > 0 && spans, "{name}: {boats} boats, {rope} rope");
    }
}

/// Fields stop where the roads are laid and a mill stands by the river the
/// map draws, both read from the refined world (review 3.5-10).
#[test]
fn fields_read_the_roads_and_rivers_of_the_map() {
    let c = cell("farm road");
    let fields = layer(c, |s, ctx| s.fields(ctx)).unwrap();
    let ways = layer(c, |s, ctx| s.ways(ctx)).unwrap();
    let left = |i: &usize| {
        let ground = &*fields.layout.squares[*i].ground;
        !fields.owned[*i] && matches!(ground, "gravel" | "cobbles")
    };
    let left: Vec<_> = (0..64 * 64).filter(left).collect();
    let road = |i: &&usize| ext(&ways.rules.squares[**i], "feature").is_some();
    let (left, laid) = (left.len(), left.iter().filter(road).count());
    assert!(left > 100 && laid * 50 >= left * 49, "{laid} of {left}");
    let mill = cell("mill");
    let house = |i: &usize| ext(&mill.map.rules.squares[*i], "building_function") == Some("mill");
    let house: Vec<_> = (0..64 * 64).filter(house).collect();
    let river = |i: &usize| mill.bare.layout.squares[*i].water_depth_ft > 0;
    let gap = |a: usize, b: usize| (a % 64).abs_diff(b % 64).max((a / 64).abs_diff(b / 64));
    let gaps = (0..64 * 64)
        .filter(river)
        .flat_map(|w| house.iter().map(move |&h| gap(w, h)));
    let gap = gaps.min().unwrap();
    assert!(gap <= 8, "{gap}");
}

/// A plan's window grows with its people, so a great city's outer streets are
/// not missed by the windows they reach.
#[test]
fn a_great_city_reaches_further() {
    let x = tektomancer_people::town::plan_radius_m(Tier::City) + 200.0;
    let window = Bbox::of([[x, -10.0], [x + 100.0, 10.0]]);
    let reach = |people| reaches(&Settlement::bare(1, 0, 0, Tier::City, people), &window, 0.0);
    assert_eq!([8_000, 120_000].map(reach), [false, true]);
}
