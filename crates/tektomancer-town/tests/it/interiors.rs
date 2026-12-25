//! Interiors (logic/10 §town-interiors, §town-wfc).

use crate::PLANS;
use std::collections::{BTreeMap, BTreeSet};
use tektomancer_tactical::catalog::WallRole;
use tektomancer_tactical::layout::EdgeAxis;
use tektomancer_town::block::frame::Want;
use tektomancer_town::block::interior::variety;
use tektomancer_town::block::wfc::furnish::Frame;
use tektomancer_town::block::wfc::rows::laid_out;
use tektomancer_town::block::wfc::{access, indoor, outdoor, report, rooms, Report};
use tektomancer_town::plan::{Building, TownPlan};
use tektomancer_town::BuildingFunction as F;

/// Every building WFC solves without relaxing.
fn solved() -> impl Iterator<Item = (&'static TownPlan, &'static Building, indoor::Plan<'static>)> {
    let all = PLANS
        .iter()
        .flat_map(|p| p.buildings.iter().map(move |b| (p, b)));
    all.filter_map(|(p, b)| indoor::solve(p, b).ok().flatten().map(|s| (p, b, s)))
}

/// Props people can step over or past.
fn passable(want: &Want) -> bool {
    matches!(
        want,
        Want::Id("prop.chair" | "prop.stool" | "prop.bench" | "prop.rug_small" | "prop.banner")
    )
}

/// From the doors, every free square is reached and every prop touched.
#[test]
fn every_interior_square_is_reachable_from_the_door() {
    let mut checked = 0;
    for (p, b, s) in solved() {
        let (w, d) = if b.front.turns() % 2 == 0 {
            (b.rect.w(), b.rect.h())
        } else {
            (b.rect.h(), b.rect.w())
        };
        assert_eq!(rooms::violations(&s.layout, w, d), 0, "{} rooms", b.id.0);
        let frame = Frame {
            w,
            d,
            layout: &s.layout,
            doors: &s.doors,
        };
        let (vocab, fill) = &s.furnished;
        assert_eq!(
            access::violations(vocab, &frame, &fill.tiles),
            0,
            "{}",
            b.id.0
        );

        let int = indoor::build(p, b).interior;
        let squares = |e: [f64; 4]| {
            let [x0, y0, x1, y1] = e.map(|v| v.round() as i64);
            (y0..y1).flat_map(move |y| (x0..x1).map(move |x| (x, y)))
        };
        let solid = || int.props.iter().filter(|pr| !passable(&pr.want));
        let blocked: BTreeSet<_> = solid().flat_map(|pr| squares(pr.extent)).collect();
        let shut: BTreeSet<_> = int
            .walls
            .iter()
            .filter(|(_, (role, _))| !matches!(role, WallRole::Door | WallRole::Gate))
            .map(|&(edge, _)| edge)
            .collect();
        let step = |a: (i64, i64), to: (i64, i64)| {
            let edge = if a.0 == to.0 {
                (a.0, a.1.max(to.1), EdgeAxis::Horizontal)
            } else {
                (a.0.max(to.0), a.1, EdgeAxis::Vertical)
            };
            b.rect.contains(to.0, to.1) && !shut.contains(&edge)
        };
        let next =
            |c: (i64, i64)| [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|d| (c.0 + d.0, c.1 + d.1));
        let mut open: Vec<_> = b
            .doors
            .iter()
            .map(|d| (d.x, d.y))
            .filter(|c| !blocked.contains(c))
            .collect();
        assert!(!open.is_empty(), "{}: every door is blocked", b.id.0);
        let mut seen: BTreeSet<(i64, i64)> = open.iter().copied().collect();
        while let Some(c) = open.pop() {
            for n in next(c) {
                if !blocked.contains(&n) && step(c, n) && seen.insert(n) {
                    open.push(n);
                }
            }
        }
        for y in b.rect.y0..b.rect.y1 {
            for x in b.rect.x0..b.rect.x1 {
                let ok = blocked.contains(&(x, y)) || seen.contains(&(x, y));
                assert!(ok, "{} {:?}: {x},{y} unreachable", b.id.0, b.function);
            }
        }
        for pr in solid() {
            let touched =
                squares(pr.extent).any(|c| next(c).iter().any(|n| seen.contains(n) && step(c, *n)));
            assert!(touched, "{}: {:?} out of reach", b.id.0, pr.want);
        }
        checked += 1;
    }
    assert!(checked > 500, "{checked} solved interiors");
}

#[test]
fn homes_have_a_fire_and_bed_and_differ() {
    for p in PLANS.iter() {
        for d in [variety::diversity(p), indoor::diversity(p)] {
            assert_eq!(d.adjacent_equal, 0, "{}: adjacent homes alike", p.name);
            assert!(
                d.homes < 20 || d.repeated_fraction() < 0.05,
                "{}: {d:?}",
                p.name
            );
        }
        for b in p.buildings.iter().filter(|b| variety::is_home(b.function)) {
            let props = indoor::build(p, b).interior.props;
            let has = |ids: &[&str]| {
                props
                    .iter()
                    .any(|pr| matches!(pr.want, Want::Id(id) if ids.contains(&id)))
            };
            let fire = has(&["prop.hearth", "prop.brazier", "prop.oven"]);
            assert!(fire && has(&["prop.bed"]), "{}: home {:?}", p.name, b.id);
        }
    }
}

/// logic/10 §town-wfc: pews stand in rows either side of a clear aisle.
#[test]
fn nave_pews_leave_a_central_aisle() {
    let mut naves = 0;
    for (_, b, s) in solved().filter(|(_, b, _)| b.function == F::Temple) {
        for ([x0, y0, x1, _], pews) in laid_out(&s, "nave", "prop.pew") {
            if x1 - x0 < 5 || pews.is_empty() {
                continue;
            }
            let mut rows: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
            for &(x, y, _) in &pews {
                rows.entry(y).or_default().insert(x);
            }
            let first = rows.values().next().unwrap();
            assert!(
                rows.len() >= 2 && rows.values().all(|r| r == first),
                "{}",
                b.id.0
            );
            let cols = s.layout.rooms.iter().map(|r| r.rect[2]).max().unwrap();
            let (vocab, fill) = &s.furnished;
            let (lo, hi) = (x0 + (x1 - x0 - 1) / 2, x0 + (x1 - x0) / 2);
            assert!(first.iter().any(|&x| x < lo) && first.iter().any(|&x| x > hi));
            for y in y0..=*rows.keys().last().unwrap() {
                for x in lo..=hi {
                    let tile = fill.tiles[(y * cols + x) as usize];
                    assert!(vocab.walkable(usize::from(tile)), "{}: {x},{y}", b.id.0);
                }
            }
            naves += 1;
        }
    }
    assert!(naves >= 2);
}

#[test]
fn outdoor_tiles_are_legal_across_chunks_and_rarely_relaxed() {
    let mut total = Report::default();
    for p in PLANS.iter() {
        total.add(&report(p));
        let site = outdoor::Site::of(p);
        let at = |v: i64| v.div_euclid(outdoor::CHUNK) + 1;
        let (cx, cy) = (at(p.origin().0), at(p.origin().1));
        let chunk = |x, y| outdoor::chunk(p, &site, x, y);
        for y in cy..cy + 3 {
            for x in cx..cx + 3 {
                let here = chunk(x, y);
                assert_eq!(outdoor::violations(&here), 0, "{} {x},{y}", p.name);
                assert_eq!(outdoor::seam_violations(&here, &chunk(x + 1, y), true), 0);
                assert_eq!(outdoor::seam_violations(&here, &chunk(x, y + 1), false), 0);
            }
        }
    }
    assert!(
        total.problems() > 1000 && total.relaxed() * 100 < total.problems(),
        "{total:?}"
    );
}
