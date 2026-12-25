//! What must hold of any settled world (logic/08), on the synthetic
//! landscape, and the realm rules on the generated one.

use crate::{params, settle, SYN};
use std::collections::{BTreeMap, BTreeSet};
use tektomancer_settle::crossings::{CrossingKind, DITCH_DM};
use tektomancer_settle::model::{Settlement, Tier};
use tektomancer_settle::num::dist_m;
use tektomancer_settle::place::TOWN_SPACING_M;
use tektomancer_settle::{tags, Society};

fn by_id(s: &Society, id: u64) -> &Settlement {
    s.settlements.iter().find(|x| x.id.get() == id).unwrap()
}

/// The 8-connected pieces of the cells `keep` accepts.
fn pieces(keep: impl Fn(usize) -> bool) -> Vec<Vec<usize>> {
    let g = &SYN.grid;
    let mut seen = vec![false; g.len()];
    let mut out = Vec::new();
    for start in 0..g.len() {
        if seen[start] || !keep(start) {
            continue;
        }
        seen[start] = true;
        let mut piece = vec![start];
        let mut at = 0;
        while at < piece.len() {
            for (j, _, _) in g.neighbours8(piece[at]) {
                if !seen[j] && keep(j) {
                    seen[j] = true;
                    piece.push(j);
                }
            }
            at += 1;
        }
        out.push(piece);
    }
    out
}

#[test]
fn settlements_avoid_water_steep_and_flooded_ground() {
    let g = &SYN.grid;
    for s in &SYN.society.settlements {
        let i = s.index(g.width);
        let dry = g.is_land(i) && !g.is_watercourse(i);
        assert!(
            dry && g.slope_md[i] <= 14_000 && g.har_dm[i] >= 15,
            "{}",
            s.name
        );
    }
}

#[test]
fn towns_keep_apart_and_villages_outnumber_them() {
    let s = &SYN.society;
    let towns: Vec<_> = s.settlements.iter().filter(|x| x.tier.is_urban()).collect();
    assert!(towns.len() >= 3);
    for (k, a) in towns.iter().enumerate() {
        for b in &towns[k + 1..] {
            let (dx, dy) = (a.cell_x.abs_diff(b.cell_x), a.cell_y.abs_diff(b.cell_y));
            let d = dist_m(i64::from(dx), i64::from(dy));
            assert!(d >= TOWN_SPACING_M, "{} and {}", a.name, b.name);
        }
    }
    let tier = |t: &str| s.stats.count_by_tier[t];
    assert!(tier("hamlet") > tier("village") && tier("village") > towns.len() as u64);
}

/// The design's figures: 0.8 ha of farmland a head, open roads wind 1.2-1.4.
#[test]
fn farmland_and_road_winding_match_the_design() {
    let st = &SYN.society.stats;
    let farm = st.farmland_ha_per_person;
    assert!((0.7..=0.9).contains(&farm), "{farm}");
    let bends = st.sinuosity_open;
    assert!((1.2..=1.4).contains(&bends), "{bends}");
}

#[test]
fn every_settlement_is_on_one_network() {
    let (g, net) = (&SYN.grid, &SYN.society.network);
    // Ferry legs join the network without being road.
    let joined = pieces(|i| net.carries(i));
    let home = |s: &Settlement| joined.iter().position(|p| p.contains(&s.index(g.width)));
    let homes: BTreeSet<_> = SYN.society.settlements.iter().map(home).collect();
    assert_eq!(homes, BTreeSet::from([Some(0)]));
    assert!(net.unreachable.is_empty());
}

#[test]
fn water_is_crossed_only_at_recorded_crossings() {
    let (g, net) = (&SYN.grid, &SYN.society.network);
    let mut at = BTreeSet::new();
    for c in &SYN.society.crossings {
        let i = g.at(c.x_m / 100, c.y_m / 100).unwrap();
        assert!(net.carries(i), "crossing {}", c.id);
        match c.water.as_str() {
            "river" => assert_eq!((g.is_watercourse(i), c.width_m), (true, g.width_m(i))),
            _ => assert_eq!(c.kind, CrossingKind::Ferry),
        }
        at.insert(i);
    }
    assert!((0..g.len()).all(|i| !g.is_water(i) || net.raster[i] == 0));
    let wet = |i: usize| {
        let channel = g.is_watercourse(i) && g.width_dm[i] >= DITCH_DM;
        net.ferry.contains_key(&i) || (net.raster[i] != 0 && channel)
    };
    for piece in pieces(wet) {
        assert!(piece.iter().any(|i| at.contains(i)), "at {}", piece[0]);
    }
}

#[test]
fn realms_cover_the_land_whole_with_closed_borders() {
    let (g, s) = (&SYN.grid, &SYN.society);
    let map = &s.realms.map;
    let n = s.realms.realms.len() as u16;
    assert!(n >= 2);
    for (i, &realm) in map.iter().enumerate() {
        assert_eq!(realm != 0, g.is_land(i), "cell {i}");
        assert!(realm <= n);
    }
    for x in &s.settlements {
        assert_eq!(u64::from(map[x.index(g.width)]), x.realm_id.get());
    }
    assert_eq!(
        tektomancer_settle::landmass::broken(g.width, g.height, map, n.into()),
        Vec::<usize>::new()
    );
    for (k, realm) in s.realms.realms.iter().enumerate() {
        let own = k as u16 + 1;
        let seat = by_id(s, realm.seat).index(g.width);
        // No exclave: a piece without the seat borders no other realm.
        for piece in pieces(|i| map[i] == own) {
            let foreign = |&i: &usize| {
                g.neighbours8(i)
                    .any(|(j, _, _)| map[j] != 0 && map[j] != own)
            };
            assert!(piece.contains(&seat) || !piece.iter().any(foreign));
        }
        // Border lines end only in pairs, on water or on the map edge.
        let mut ends: BTreeMap<[i64; 2], u32> = BTreeMap::new();
        for line in &realm.borders {
            let (a, b) = (line[0], line[line.len() - 1]);
            if a != b {
                *ends.entry(a).or_default() += 1;
                *ends.entry(b).or_default() += 1;
            }
        }
        for (p, count) in ends {
            let (x, y) = (p[0] / 100, p[1] / 100);
            let coast = [(x - 1, y - 1), (x, y - 1), (x - 1, y), (x, y)]
                .iter()
                .any(|&(x, y)| g.at(x, y).is_none_or(|j| !g.is_land(j)));
            assert!(count % 2 == 0 || coast, "realm {own} at {p:?}");
        }
    }
    assert!(s.stats.border_on_river_or_ridge_pm >= 900);
}

#[test]
fn seats_are_largest_and_no_realm_has_three_cities() {
    let s = &SYN.society;
    for r in &s.realms.realms {
        let members = s.settlements.iter().filter(|x| x.realm_id.get() == r.id);
        let largest = members.clone().map(|x| x.population).max().unwrap();
        assert_eq!(by_id(s, r.seat).population, largest, "realm {}", r.id);
        assert!(members.filter(|x| x.tier == Tier::City).count() <= 2);
    }
}

/// Called with the generated world's society: one or two cities a realm, the
/// seat among them, seats spread, land and people shared, rank-size kept.
pub fn micro_realms(s: &Society) {
    let (st, r) = (&s.stats, &s.stats.realm);
    let n = s.realms.realms.len();
    assert!(n >= 2);
    assert_eq!(r.cities_per_realm.len(), n);
    assert!(r.cities_per_realm.iter().all(|c| (1..=2).contains(c)));
    for realm in &s.realms.realms {
        let seat = by_id(s, realm.seat);
        let members = realm.settlements.iter().map(|&id| by_id(s, id).population);
        assert_eq!(
            (seat.tier, seat.population),
            (Tier::City, members.max().unwrap())
        );
    }
    assert!(r.seat_nn_min_km >= 0.4 * r.seat_lattice_km, "{r:?}");
    assert!(r.people_to_seat_p90_km <= r.seat_lattice_km, "{r:?}");
    let fair = 1000 / n as u32;
    assert!(r.land_share_max_pm <= 2 * fair, "{r:?}");
    assert!(r.land_share_max_pm * 2 <= r.land_share_min_pm * 9, "{r:?}");
    assert!(
        r.people_share_max_pm * 2 <= r.people_share_min_pm * 5,
        "{r:?}"
    );
    assert!(
        (-1.2..=-0.8).contains(&st.rank_size_slope),
        "{}",
        st.rank_size_slope
    );
    assert!(st.rank_size_r2 >= 0.8, "{}", st.rank_size_r2);
}

#[test]
fn names_are_plain_glossed_and_unique_worldwide() {
    let s = &SYN.society;
    let mut all: Vec<(&str, &str)> = Vec::new();
    all.extend(s.settlements.iter().map(|x| (&*x.name, &*x.name_gloss)));
    all.extend(s.passes.iter().map(|x| (&*x.name, &*x.name_gloss)));
    all.extend(s.realms.realms.iter().map(|x| (&*x.name, &*x.name_gloss)));
    all.extend(s.gazetteer.iter().map(|x| (&*x.name, &*x.name_gloss)));
    let mut seen = BTreeSet::new();
    for (name, gloss) in all {
        let plain = |c: char| c.is_ascii_alphabetic() || " '-".contains(c);
        assert!(!name.is_empty() && !gloss.is_empty());
        assert!(name.chars().all(plain), "{name}");
        assert!(
            seen.insert(tektomancer_names::scope::skeleton(name)),
            "{name} twice"
        );
    }
    assert!(s
        .realms
        .realms
        .iter()
        .all(|r| r.name_gloss.to_ascii_lowercase().contains("mark")));
    for (k, f) in s.gazetteer.iter().enumerate() {
        assert_eq!(f.id, k as u64 + 1);
        assert!((1..=5).contains(&f.rank));
    }
}

/// With no towns the first village is the hub; it is not "cut off".
#[test]
fn stand_in_hub_is_not_reported_unreachable() {
    let f = settle(params(7, 1));
    let rural: Vec<_> = f
        .society
        .settlements
        .iter()
        .filter(|s| !s.tier.is_urban())
        .cloned()
        .collect();
    let sites = tags::compute(&f.grid, 7).unwrap();
    let cs = tektomancer_settle::cost::CostSurface::terrain(&f.grid, &sites, 7).unwrap();
    let net = tektomancer_settle::roads::build(&f.grid, &cs, &rural);
    let hub = rural.iter().find(|s| s.tier == Tier::Village).unwrap();
    assert!(!net.unreachable.contains(&hub.id.get()));
}
