//! Rules on hand-made ground: ports, floods, crossings, roads, features,
//! town sizes and realm territory (logic/08).

use crate::{flat_cost, grass, land, sea, town, village};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use tektomancer::TerrainKind::{Lake, Land, Sea};
use tektomancer::{Cover, TerrainKind};
use tektomancer_names::PlaceKind;
use tektomancer_settle::central::town_score;
use tektomancer_settle::cost::{max_grade_pct, CostSurface};
use tektomancer_settle::crossings::{self, CrossingKind};
use tektomancer_settle::features::Peak;
use tektomancer_settle::gazetteer::{find, Thresholds};
use tektomancer_settle::grid::Grid;
use tektomancer_settle::hand::{self, UNKNOWN_DM};
use tektomancer_settle::model::{Settlement, Tier, CITY_MIN};
use tektomancer_settle::roads::{self, Network, RoadClass};
use tektomancer_settle::tags::{self, HARBOUR, NAVIGABLE};
use tektomancer_settle::{landmass, names, place, primacy, realms, route, suitability, townsize};

/// A channel of `width_dm` and `discharge_milli` along row 20 of flat land.
fn river(width_dm: u32, discharge_milli: u32) -> Grid {
    let mut g = land(60, 40, 20_000);
    for x in 0..60 {
        let i = g.at(x, 20).unwrap();
        (g.order[i], g.width_dm[i], g.discharge_milli[i]) = (5, width_dm, discharge_milli);
        (g.drainage[i], g.height_mm[i], g.har_dm[i]) = (50_000, 18_000, 0);
    }
    g
}

#[test]
fn navigable_means_wide_deep_and_at_the_bank() {
    // 8 m and 4 m³/s is a ford; 40 m and 100 m³/s is about 1.6 m deep.
    let ford = tags::compute(&river(80, 4_000), 42).unwrap();
    assert!(ford.tags.iter().all(|t| t & NAVIGABLE == 0));
    let mut g = river(400, 100_000);
    g.height_mm[23 * 60..].fill(48_000);
    let sites = tags::compute(&g, 42).unwrap();
    let quay = |y| sites.tags[g.at(30, y).unwrap()] & NAVIGABLE != 0;
    assert_eq!((quay(21), quay(23)), (true, false));
}

/// An inlet 5 cells wide and 5 m deep running east from the sea to x = 30.
fn inlet(shore_mm: i32, slope_md: u16) -> (Grid, usize) {
    let mut g = land(60, 45, shore_mm);
    for i in 0..g.len() {
        let (x, y) = g.xy(i);
        g.slope_md[i] = slope_md;
        if x < 5 || ((20..25).contains(&y) && x <= 30) {
            (g.terrain[i], g.height_mm[i]) = (Sea, -5_000);
        }
    }
    let head = g.at(31, 22).unwrap();
    (g, head)
}

#[test]
fn harbour_is_a_low_gentle_sheltered_landing() {
    for (case, shore_mm, slope_md, want) in [
        ("landing", 2_000, 2_000, true),
        ("40 m cliff", 40_000, 2_000, false),
        ("20 degree shore", 2_000, 20_000, false),
    ] {
        let (g, head) = inlet(shore_mm, slope_md);
        let sites = tags::compute(&g, 42).unwrap();
        assert_eq!(sites.tags[head] & HARBOUR != 0, want, "{case}");
    }
    let (mut g, head) = inlet(2_000, 2_000);
    let (hx, hy) = g.xy(head);
    for i in 0..g.len() {
        if g.xy(i).0 >= hx + 2 && g.is_land(i) {
            g.height_mm[i] = 27_000;
        }
    }
    let sites = tags::compute(&g, 42).unwrap();
    let above = g.at(hx + 2, hy).unwrap();
    assert_eq!(
        (sites.tags[head] & HARBOUR, sites.tags[above] & HARBOUR),
        (HARBOUR, 0)
    );
}

/// Sea in the west, a lake in the north-east, a shore rising 1 m a cell; no
/// height above the river is known.
fn shore() -> Grid {
    let mut g = sea(30, 20);
    grass(&mut g, (10, 0), (30, 20), 0);
    for i in 0..g.len() {
        let (x, y) = g.xy(i);
        if x >= 26 && y < 4 {
            (g.terrain[i], g.height_mm[i]) = (Lake, 15_000);
        } else if x >= 10 {
            g.height_mm[i] = ((x - 10) * 1000 + 500) as i32;
            g.har_dm[i] = UNKNOWN_DM;
        }
    }
    g
}

#[test]
fn unknown_flood_height_is_measured_from_water() {
    let mut g = shore();
    let [low, up, by_lake, kept] =
        [(10, 10), (16, 10), (25, 1), (20, 10)].map(|(x, y)| g.at(x, y).unwrap());
    g.har_dm[kept] = 7;
    let r = hand::resolve(&mut g).unwrap();
    assert!(r.measured > 0 && r.refused == 0);
    // Below the 1.5 m flood line: no town and no plough.
    assert_eq!((g.har_dm[low], g.har_dm[up], g.har_dm[kept]), (5, 65, 7));
    assert!(tags::refused(&g, low) && !tags::arable(&g, low) && !tags::refused(&g, up));
    // Beside a lake the height is above its spill level, the lowest shore.
    let spill = (0..g.len())
        .filter(|&j| g.is_land(j) && g.neighbours4(j).any(|k| g.terrain[k] == Lake))
        .map(|j| g.height_mm[j])
        .min()
        .unwrap();
    assert_eq!(
        i32::from(g.har_dm[by_lake]),
        (g.height_mm[by_lake] - spill) / 100
    );
    let mut dry = land(4, 4, 0);
    dry.har_dm.fill(UNKNOWN_DM);
    assert_eq!(hand::resolve(&mut dry).unwrap().refused, 16);
}

#[test]
fn ditches_under_two_metres_are_not_crossed() {
    // A 1 m ditch and a 6 m stream across a road.
    let mut g = land(30, 20, 20_000);
    for (x, width_dm) in [(10, 10), (20, 60)] {
        for y in 0..20 {
            let i = g.at(x, y).unwrap();
            (g.order[i], g.width_dm[i], g.har_dm[i]) = (1, width_dm, 0);
        }
    }
    let mut net = Network {
        raster: vec![0; g.len()],
        ..Network::default()
    };
    net.raster[10 * 30..11 * 30].fill(2);
    let (found, _) = crossings::crossings(&g, &net, &[]).unwrap();
    let got: Vec<_> = found.iter().map(|c| (c.width_m, c.kind)).collect();
    assert_eq!(got, [(6, CrossingKind::Ford)]);
}

#[test]
fn ferries_cross_the_sea_without_road_on_water() {
    let mut g = land(60, 20, 20_000);
    for i in 0..g.len() {
        if (25..45).contains(&g.xy(i).0) {
            (g.terrain[i], g.height_mm[i]) = (Sea, -6_000);
        }
    }
    let towns = [town(1, 10, 10, 3000), town(2, 50, 10, 3000)];
    let net = roads::build(&g, &flat_cost(&g), &towns);
    assert!(net.unreachable.is_empty());
    assert!((0..g.len()).all(|i| !g.is_water(i) || net.raster[i] == 0));
    for p in net.roads.iter().flat_map(|r| r.segments.iter().flatten()) {
        assert!(g.is_land(g.at(p[0] / 100, p[1] / 100).unwrap()), "{p:?}");
    }
    let (found, _) = crossings::crossings(&g, &net, &towns).unwrap();
    let ferry = |c: &crossings::Crossing| c.kind == CrossingKind::Ferry && c.water == "sea";
    assert!(found.iter().any(ferry));
}

/// Shortest distance over road cells from `a` to `b`, metres.
fn by_road(g: &Grid, raster: &[u8], a: usize, b: usize) -> u64 {
    let mut dist = vec![u64::MAX; g.len()];
    let mut heap = BinaryHeap::from([Reverse((0_u64, a))]);
    dist[a] = 0;
    while let Some(Reverse((d, i))) = heap.pop() {
        for (j, dx, dy) in g.neighbours8(i) {
            let nd = d + if dx != 0 && dy != 0 { 141 } else { 100 };
            if raster[j] != 0 && nd < dist[j] {
                dist[j] = nd;
                heap.push(Reverse((nd, j)));
            }
        }
    }
    dist[b]
}

#[test]
fn neighbouring_towns_are_not_left_on_a_tree() {
    // Towns on the corners of a 10 km square: a spanning tree leaves one
    // pair 30 km apart by road.
    let g = land(140, 140, 10_000);
    let towns = [(20, 20), (120, 20), (120, 120), (20, 120)]
        .iter()
        .enumerate()
        .map(|(k, &(x, y))| town(k as u64 + 1, x, y, 3000))
        .collect::<Vec<_>>();
    let net = roads::build(&g, &flat_cost(&g), &towns);
    for (k, a) in towns.iter().enumerate() {
        let b = &towns[(k + 1) % 4];
        let road = by_road(&g, &net.raster, a.index(g.width), b.index(g.width));
        assert!(road <= 15_000, "{road} m from {}", a.id);
    }
}

#[test]
fn highways_climb_across_a_slope_within_their_grade() {
    for grade_pct in [10, 25] {
        let mut g = land(80, 80, 0);
        let row = |y: i64| (y * 1000 * grade_pct) as i32;
        g.height_mm = (0..g.len()).map(|i| row(g.xy(i).1)).collect();
        let cs = flat_cost(&g);
        let (a, b) = (g.at(40, 10).unwrap(), g.at(40, 50).unwrap());
        let path = |c| route::find(&g, &cs, &|_| false, a, b, c).unwrap().cells;
        let detour = |c| route::length_m(&g, &path(c)) as f64 / 4000.0;
        if grade_pct == 25 {
            assert!(detour(RoadClass::Footpath) < 1.1);
            assert!((1.3..=2.0).contains(&detour(RoadClass::Highway)));
            continue;
        }
        // Straight up is over a highway's 8 %; a diagonal is within it.
        let cells = path(RoadClass::Highway);
        let steep = cells.windows(2).filter(|w| {
            let ((ax, ay), (bx, by)) = (g.xy(w[0]), g.xy(w[1]));
            let run = if ax != bx && ay != by { 141 } else { 100 };
            let rise = i64::from((g.height_mm[w[1]] - g.height_mm[w[0]]).abs());
            rise * 100 > max_grade_pct(RoadClass::Highway) * run * 1000
        });
        assert!(steep.count() * 10 <= cells.len());
    }
}

/// 80 × 80 cells with a stream down the middle; `rock` marks bare rock.
fn farmland(rock: impl Fn(i64) -> bool) -> Grid {
    let mut g = land(80, 80, 50_000);
    for i in 0..g.len() {
        let (x, _) = g.xy(i);
        g.slope_md[i] = 2000;
        if x == 40 {
            (g.order[i], g.width_dm[i], g.har_dm[i]) = (2, 40, 0);
        } else if rock(x) {
            g.cover[i] = Cover::Rock;
        }
    }
    g
}

#[test]
fn density_counts_all_land_and_people_follow_capacity() {
    // 64 km² at 15 people a km².
    for rocky in [false, true] {
        let g = farmland(|x| rocky && !(30..=50).contains(&x));
        let sites = tags::compute(&g, 1).unwrap();
        let suit = suitability::compute(&g, &sites).unwrap();
        let p = place::place(&g, &sites, &suit, crate::params(1, 15)).unwrap();
        assert_eq!(p.target_population, 960);
        assert!(!p.settlements.is_empty());
        let inside = |s: &Settlement| (30..=50).contains(&s.cell_x);
        assert!(!rocky || p.settlements.iter().all(inside));
    }
}

#[test]
fn site_tags_draw_trade_once_per_kind() {
    let score = |soil, bits| town_score(700, soil, bits, 0);
    let harbour = tags::HARBOUR | tags::ESTUARY;
    assert!(score(450, tags::CONFLUENCE) > score(150, harbour));
    assert_eq!(score(150, harbour | tags::COAST), score(150, harbour));
    for bit in [tags::ORE, tags::SALT] {
        assert!(town_score(600, 300, bit, 0) >= town_score(600, 300, 0, 0) + 50);
    }
    for bit in [tags::PASS, tags::DEFENSIBLE, tags::ORE, tags::SALT] {
        assert!(townsize::advantage_pm(bit) >= 1150, "{bit:#x}");
    }
    assert_eq!(
        names::site_of(tags::ESTUARY | tags::FORD, false),
        names::Site::Mouth
    );
    assert_eq!(names::site_of(tags::ORE, false), names::Site::Plain);
    assert_eq!(names::site_of(tags::ORE, true), names::Site::Delve);
}

#[test]
fn town_sizes_follow_hinterland_not_rank() {
    // Five towns in a row, each with the same villages.
    let row = |harbour: Option<u32>| {
        let mut s = Vec::new();
        for t in 0..5 {
            let mut x = town(s.len() as u64 + 1, 400 * t + 200, 200, 1000);
            if harbour == Some(t) {
                x.tag_bits = tags::HARBOUR;
            }
            s.push(x);
            for v in 0..8 {
                s.push(village(s.len() + 1, 400 * t + 150 + 12 * v, 260, 400));
            }
        }
        townsize::size(&mut s, 15_000);
        let towns: Vec<u32> = s
            .iter()
            .filter(|x| x.tier.is_urban())
            .map(|x| x.population)
            .collect();
        (towns, tektomancer_settle::stats::rank_size_fit(&s).0)
    };
    let (equal, slope) = row(None);
    assert_eq!(equal.iter().sum::<u32>(), 15_000);
    assert!(equal.iter().all(|p| p.abs_diff(equal[0]) <= 1) && slope > -0.05);
    let (port, _) = row(Some(2));
    assert!(port[2] > port[0] && port[2] > port[4]);
}

fn total(s: &[Settlement]) -> u64 {
    s.iter().map(|x| u64::from(x.population)).sum()
}

#[test]
fn the_seat_becomes_the_first_city() {
    let mut s = vec![
        town(1, 0, 0, 4000),
        town(2, 5, 0, 3000),
        town(3, 9, 0, 1200),
    ];
    s.extend((0..60).map(|k| village(4 + k, 1, 1, 400)));
    s.extend((0..60).map(|k| Settlement::bare(64 + k, 2, 2, Tier::Hamlet, 50)));
    let before = total(&s);
    let slots = vec![0; s.len()];
    primacy::apply(&mut s, &[1], &slots);
    assert_eq!((s[1].tier, s[1].rank), (Tier::City, 1));
    assert!(s[1].population >= CITY_MIN && s[0].population > s[2].population);
    assert_eq!(s.iter().filter(|x| x.tier == Tier::City).count(), 1);
    assert!(total(&s).abs_diff(before) * 100 <= before);
    let mut small = vec![town(1, 0, 0, 2000), village(2, 0, 0, 300)];
    primacy::apply(&mut small, &[0], &[0, 0]);
    assert_eq!((small[0].population, small[0].rank), (2000, 1));
}

#[test]
fn city_cap_moves_people_instead_of_deleting_them() {
    for (seat, second, third, villages) in [(12_000, 10_500, 9_000, 40), (9_000, 8_500, 30_000, 0)]
    {
        let mut s: Vec<_> = [seat, second, third]
            .iter()
            .enumerate()
            .map(|(k, &p)| Settlement::bare(k as u64 + 1, k as u32 * 9, 0, Tier::City, p))
            .collect();
        s.push(town(4, 29, 0, 3_000));
        s.extend((0..villages).map(|k| village(5 + k, 1, 1, 300)));
        let before = total(&s);
        let slots = vec![0; s.len()];
        primacy::cap(&mut s, &[0], &slots);
        assert_eq!(
            s.iter().filter(|x| x.tier == Tier::City).count(),
            primacy::MAX_CITIES
        );
        assert_eq!(total(&s), before);
        let capped = s[4..]
            .iter()
            .all(|v| v.tier == Tier::Village && v.population <= 999);
        assert!(capped);
        if villages > 0 {
            assert_eq!((s[2].tier, s[2].population), (Tier::Town, CITY_MIN - 1));
        }
    }
}

/// Sea in the west, a bay, two lakes, an island, two islets, a peninsula and
/// a ridge of five summits.
fn features() -> (Grid, Vec<Peak>) {
    let mut g = sea(640, 480);
    let paint =
        |g: &mut Grid, x: std::ops::Range<usize>, y: std::ops::Range<usize>, t: TerrainKind| {
            for i in y.flat_map(|y| x.clone().map(move |x| y * 640 + x)) {
                (g.terrain[i], g.height_mm[i]) = (t, if t == Land { 100_000 } else { -1000 });
            }
        };
    let disc = |g: &mut Grid, (cx, cy, r): (i64, i64, i64), t: TerrainKind| {
        for i in 0..g.len() {
            let (x, y) = g.xy(i);
            if (x - cx).pow(2) + (y - cy).pow(2) <= r * r {
                (g.terrain[i], g.height_mm[i]) = (t, if t == Land { 100_000 } else { -1000 });
            }
        }
    };
    paint(&mut g, 150..640, 0..480, Land);
    disc(&mut g, (230, 240, 50), Sea);
    paint(&mut g, 150..185, 231..249, Sea);
    paint(&mut g, 400..430, 60..90, Lake);
    paint(&mut g, 400..460, 380..400, Lake);
    disc(&mut g, (60, 60, 12), Land);
    paint(&mut g, 30..35, 300..305, Land);
    paint(&mut g, 100..150, 400..412, Land);
    let peaks = (0..5)
        .map(|k| {
            let cell = 240 * 640 + 300 + k * 15;
            g.height_mm[cell..cell + 15].fill(1_800_000);
            g.height_mm[cell] = 2_000_000;
            Peak {
                cell,
                height_m: 2000,
            }
        })
        .collect();
    (g, peaks)
}

#[test]
fn a_made_world_yields_its_features() {
    let (g, peaks) = features();
    let least = Thresholds {
        sea_ha: 30_000,
        bay_ha: 3_000,
        lake_ha: 500,
        island_ha: 400,
        cape_ha: 300,
        forest_ha: 5_000,
        marsh_ha: 2_000,
        ..Thresholds::default()
    };
    let found = find(&g, &peaks, &least);
    let of = |k| found.iter().filter(move |f| f.kind == k);
    let counts = [
        PlaceKind::Sea,
        PlaceKind::Bay,
        PlaceKind::Lake,
        PlaceKind::Island,
        PlaceKind::Mountain,
        PlaceKind::Forest,
        PlaceKind::Marsh,
    ]
    .map(|k| of(k).count());
    assert_eq!(counts, [1, 1, 2, 1, 1, 0, 0]);
    assert_eq!(found.len(), 6 + of(PlaceKind::Cape).count());
    // The peninsula's tip.
    assert!(of(PlaceKind::Cape).any(|c| {
        (10_000..15_000).contains(&c.anchor_m[0]) && (40_000..41_300).contains(&c.anchor_m[1])
    }));
    let range = of(PlaceKind::Mountain).next().unwrap();
    assert_eq!((range.detail, range.path_m.as_ref().unwrap().len()), (5, 5));
    assert_eq!(
        of(PlaceKind::Lake).filter(|l| l.path_m.is_some()).count(),
        1
    );
    for f in &found {
        let mut points = vec![f.anchor_m];
        points.extend(f.path_m.iter().flatten().copied());
        assert!(points.len() <= 25);
        for p in points {
            let t = g.terrain[g.at(p[0] / 100, p[1] / 100).unwrap()];
            let want = match f.kind {
                PlaceKind::Sea | PlaceKind::Bay => Sea,
                PlaceKind::Lake => Lake,
                _ => Land,
            };
            let [x0, y0, x1, y1] = f.extent_m;
            let within = (x0..=x1).contains(&p[0]) && (y0..=y1).contains(&p[1]);
            assert!(t == want && within, "{:?} at {p:?}", f.kind);
        }
    }
}

/// A grass strip 240 × 60 with two towns and a village every 6 cells.
fn strip(height: usize) -> (Grid, Vec<Settlement>) {
    let mut g = sea(240, height);
    grass(&mut g, (0, 0), (240, 60), 50_000);
    let mut s = vec![town(1, 20, 30, 5000), town(2, 70, 30, 5000)];
    villages(&mut s, 0..240, 0..60);
    (g, s)
}

fn villages(s: &mut Vec<Settlement>, x: std::ops::Range<u32>, y: std::ops::Range<u32>) {
    for y in (y.start + 3..y.end).step_by(6) {
        for x in (x.start + 3..x.end).step_by(6) {
            s.push(village(s.len() + 1, x, y, 300));
        }
    }
}

fn ground(g: &Grid) -> (tags::Sites, CostSurface) {
    let sites = tags::compute(g, 1).unwrap();
    let cs = CostSurface::terrain(g, &sites, 1).unwrap();
    (sites, cs)
}

/// The larger over the smaller of the first two realms' cells and people.
fn balance(g: &Grid, map: &[u16], s: &[Settlement]) -> (f64, f64) {
    let ratio = |of: &dyn Fn(u16) -> u64| {
        let (a, b) = (of(1), of(2));
        a.max(b) as f64 / a.min(b).max(1) as f64
    };
    let land = ratio(&|r| map.iter().filter(|&&m| m == r).count() as u64);
    let people = ratio(&|r| {
        let own = s.iter().filter(|x| map[x.index(g.width)] == r);
        own.map(|x| u64::from(x.population)).sum()
    });
    (land, people)
}

#[test]
fn bunched_seats_still_share_land_and_people() {
    // The plain flood splits at x = 45 and gives the east four times as
    // much. An island with its own seat must not stop the mainland's.
    for island in [false, true] {
        let (mut g, mut s) = strip(100);
        let mut seats = vec![0, 1];
        if island {
            grass(&mut g, (100, 80), (110, 90), 50_000);
            seats.push(s.len());
            s.push(town(9999, 105, 85, 1500));
        }
        let (sites, cs) = ground(&g);
        let t = realms::territory(&g, &sites, &cs, &seats, &s).unwrap();
        let (cells, people) = balance(&g, &t.map, &s);
        assert!(cells <= 4.5 && people <= 2.5, "{cells} {people}");
        assert_eq!(
            (t.map[s[0].index(g.width)], t.map[s[1].index(g.width)]),
            (1, 2)
        );
        if island {
            assert_eq!(t.map.iter().filter(|&&m| m == 3).count(), 100);
        }
    }
}

#[test]
fn a_squeezed_seat_is_reported_starved() {
    let (g, mut s) = strip(60);
    (s[0].cell_x, s[1].cell_x) = (2, 5);
    let third = s.len();
    s.push(town(9999, 200, 30, 5000));
    let (sites, cs) = ground(&g);
    let starved = |seats: &[usize]| {
        let t = realms::territory(&g, &sites, &cs, seats, &s).unwrap();
        tektomancer_settle::balance::starved(&g, &t.map, &s, seats.len())
    };
    assert!(matches!(starved(&[0, 1, third]), Some(0 | 1)));
    assert_eq!(starved(&[0, third]), None);
}

/// The strip, a large island with a town at `town_x` and an islet.
fn archipelago(town_x: u32, top: u32) -> (Grid, Vec<Settlement>, usize) {
    let (mut g, mut s) = strip(120);
    grass(
        &mut g,
        (80, i64::from(top)),
        (160, i64::from(top) + 30),
        50_000,
    );
    grass(&mut g, (200, 62), (205, 67), 50_000);
    let island = s.len();
    s.push(town(island as u64 + 1, town_x, top + 15, 1500));
    villages(&mut s, 80..160, top..top + 30);
    (g, s, island)
}

#[test]
fn large_islands_are_never_ruled_across_the_sea() {
    // A near island with its town at the far end; a mainland seat is nearer
    // its western shore. A far island whose town is not yet a seat.
    for (town_x, top, is_seat) in [(158, 62, true), (120, 75, false)] {
        let (g, s, island) = archipelago(town_x, top);
        let (sites, cs) = ground(&g);
        let (seats, t) = if is_seat {
            let seats = vec![0, 1, island];
            let t = realms::territory(&g, &sites, &cs, &seats, &s).unwrap();
            (seats, t)
        } else {
            realms::settle(&g, &sites, &cs, vec![0, 1], &s, &s).unwrap()
        };
        assert!(seats.contains(&island));
        let own = t.map[s[island].index(g.width)];
        for y in top..top + 30 {
            for x in 80..160 {
                assert_eq!(t.map[g.at(x, i64::from(y)).unwrap()], own, "{x},{y}");
            }
        }
        if !is_seat {
            assert_eq!(
                landmass::broken(g.width, g.height, &t.map, seats.len()),
                Vec::<usize>::new()
            );
        }
        // The islet by the mainland is still governed, from the mainland.
        let islet = t.map[g.at(202, 64).unwrap()];
        assert!(islet != 0 && (is_seat || islet != own));
    }
}
