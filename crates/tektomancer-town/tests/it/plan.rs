//! What must hold of any plan (logic/10 §town-footprints, §town-walls).

use crate::PLANS;
use std::collections::BTreeMap;
use tektomancer_town::block::{self, Window, MAX_WINDOW};
use tektomancer_town::function::{BuildingFunction as F, MixKey};
use tektomancer_town::plan::{check, grid::Kind, grid::SQUARE_M, spec, StreetClass, TownPlan};
use tektomancer_town::site::TerrainInput;
use tektomancer_town::{geom, samples, TownError};

pub fn keeps_its_rules(p: &TownPlan, terrain: &TerrainInput) {
    let name = &p.name;
    assert!(
        check::overlaps(p).is_empty(),
        "{name}: overlapping buildings"
    );
    assert_eq!(check::unreachable(p), [], "{name}: unreachable");
    for b in p.buildings.iter().filter(|b| b.function.walled()) {
        let d = b.doors[0];
        assert_eq!(d.side, b.front, "{name}: {:?} faces away", b.id);
        let inside = |(x, y)| b.rect.contains(x, y);
        assert!(
            inside((d.x, d.y)) && !inside(d.outside()),
            "{name}: {:?}",
            b.id
        );
    }
    let wet = |x: i64, y: i64| {
        let at = |v: i64| (v as f64 + 0.5) * SQUARE_M;
        (terrain.water)(geom::v2(at(x), at(y)))
    };
    assert!(
        check::water(p, &wet).is_empty(),
        "{name}: {:?}",
        check::water(p, &wet)
    );
    assert_eq!(p.wall.is_some(), p.tier.is_walled(), "{name}");
    if let Some(wall) = &p.wall {
        assert!(!check::escapes(p, false), "{name}: the wall has a gap");
        assert!(check::escapes(p, true), "{name}: the gates do not open");
        for g in &wall.gates {
            let Some(street) = g.street else { continue };
            assert_eq!(p.streets[usize::from(street.0)].class, StreetClass::Main);
            let (i, j) = p.grid.cell_of(g.point);
            let mut by = (-3..=3).flat_map(|y| (-3..=3).map(move |x| (i + x, j + y)));
            assert!(
                by.any(|(x, y)| p.grid.kind_at(x, y) == Kind::Gate),
                "{name}"
            );
        }
    }
}

#[test]
fn sample_plans_keep_their_rules() {
    for (p, name) in PLANS.iter().zip(samples::NAMES) {
        keeps_its_rules(p, &samples::by_name(name).unwrap().1);
    }
    assert!(!PLANS[0].bridges.is_empty(), "Aldermere bridges its river");
}

#[test]
fn the_building_mix_asked_for_is_built() {
    for (p, name) in PLANS.iter().zip(samples::NAMES) {
        let mut want: BTreeMap<F, u32> = BTreeMap::new();
        for (key, n) in &samples::by_name(name).unwrap().0.buildings {
            if let MixKey::Building(f) = F::parse_mix(key) {
                *want.entry(f).or_default() += n;
            }
        }
        assert_eq!(check::built_mix(p), want, "{name}: {:?}", p.notes);
    }
}

/// Building ids are 1-based, shared with their specs, and strings on the
/// wire.
#[test]
fn specs_carry_the_plan_ids() {
    for p in PLANS.iter() {
        let specs = spec::specs(p);
        assert_eq!(specs.len(), p.buildings.len());
        for (i, (s, b)) in specs.iter().zip(&p.buildings).enumerate() {
            assert_eq!((b.id.0, s.id), (i as u64 + 1, b.id));
            assert_eq!((s.function, s.settlement_id), (b.function, p.site));
        }
    }
    let json = serde_json::to_string(&spec::specs(&PLANS[3])[0]).unwrap();
    assert!(
        json.contains(r#""id":"1""#) && json.contains(r#""settlement_id":"404""#),
        "{json}"
    );
}

#[test]
fn empty_sites_and_bad_windows_are_refused() {
    let (mut site, terrain) = samples::by_name("thornby").unwrap();
    site.population = 0;
    let got = tektomancer_town::generate(&site, &terrain, 1);
    assert!(matches!(got, Err(TownError::Site { .. })), "{got:?}");
    for (w, h) in [(0, 1), (1, 0), (MAX_WINDOW + 1, 1), (1, MAX_WINDOW + 1)] {
        let got = block::generate(&PLANS[1], Window { x: 0, y: 0, w, h });
        assert!(matches!(got, Err(TownError::Window(_))), "{w}x{h}");
    }
    assert!(samples::by_name("atlantis").is_none());
}
