//! What must hold of any generated settlement, whatever the digests say.

use crate::gate::gate;
use crate::{city, everyone, hamlet, place, port, town, village, Place, SEED};
use std::collections::{BTreeMap, BTreeSet};
use tektomancer_npc::ranks::{civic_cap, civic_office, job_rank, lifestyle_band, office_rank};
use tektomancer_npc::{
    commoner, generate_population, npc, BuildingFunction, BuildingId, Generator,
};
use tektomancer_npc::{JobCategory, NotableSlot, Npc, NpcError, NpcId, RelationKind, SettlementId};
use tektomancer_npc::{SocialRank, Tier};

/// The generator's budget (logic/13): a city of 20,000 within a second.
#[test]
#[ignore = "release gate"]
fn gate_npc_city_20k() {
    let (profile, buildings) = place(Tier::City, 20_000, 170, "southern", &[]);
    gate("npc_city_20k", 1_000, || {
        generate_population(SEED, &profile, &buildings).unwrap()
    });
}

#[test]
fn everyone_is_housed_and_every_post_is_filled() {
    for (profile, buildings) in [hamlet(), village(), town(), port()] {
        let p = generate_population(SEED, &profile, &buildings).unwrap();
        for b in &buildings {
            assert!(
                p.workers(b.id).len() >= usize::from(b.workplace_slots),
                "{b:?}"
            );
            assert!(p.residents(b.id).len() <= usize::from(b.capacity), "{b:?}");
        }
        let housed: usize = p.households.iter().map(|h| h.members.len()).sum();
        assert_eq!(
            (housed, p.roster.len()),
            (profile.population as usize, housed)
        );
    }
}

/// Every tie is returned, families share a name and a home, and parents are
/// old enough.
#[test]
fn ties_hold_both_ways() {
    use RelationKind::{Child, Employer, Friend, Landlord, Lodger, Parent, Rival, Sibling, Spouse};
    for (profile, buildings) in [hamlet(), village(), port()] {
        let people = everyone(&Generator::new(SEED, &profile, &buildings).unwrap());
        let by_id: BTreeMap<NpcId, &Npc> = people.iter().map(|n| (n.id, n)).collect();
        for n in &people {
            for r in &n.relationships {
                let other = by_id[&r.other];
                let mut back = other.relationships.iter();
                let back = back.any(|b| b.other == n.id && b.kind == r.kind.inverse());
                let home = other.household == n.household;
                let family = home && other.name.family == n.name.family;
                let holds = match r.kind {
                    Parent => family && other.age >= n.age + 16,
                    Child | Sibling | Spouse => family,
                    Landlord | Lodger => home,
                    Friend | Rival => !home,
                    Employer => n.employer == Some(r.other),
                    _ => true,
                };
                assert!(back && holds && other.id != n.id, "{r:?} of {}", n.id);
            }
        }
    }
}

/// Shares of the working people, percent: the farms, crafts and boats a
/// settlement of its kind lives on.
#[test]
fn the_mix_of_work_fits_the_place() {
    use JobCategory::{Agriculture, Craft, Dependent, Maritime};
    let cases: [(Place, JobCategory, _); 6] = [
        (hamlet(), Agriculture, 60..=85),
        (village(), Agriculture, 60..=85),
        (town(), Agriculture, 5..=35),
        (town(), Craft, 5..=60),
        (port(), Maritime, 15..=55),
        (city(), Agriculture, 0..=10),
    ];
    for ((profile, buildings), category, expected) in cases {
        let p = generate_population(SEED, &profile, &buildings).unwrap();
        let counts: BTreeMap<_, _> = p.category_counts().into_iter().collect();
        let working = p.population - counts[&Dependent];
        let share = 100 * counts[&category] / working;
        assert!(
            expected.contains(&share),
            "{}: {category:?} {share}",
            profile.name
        );
        // One master smith serves at least 150 people; inns have one keeper.
        let smiths = u32::try_from(p.by_job("smith").len()).unwrap();
        assert!(smiths * 150 <= p.population.max(150));
        let inns = buildings
            .iter()
            .filter(|b| b.function == BuildingFunction::Inn);
        assert_eq!(p.by_job("innkeeper").len(), inns.count());
    }
}

/// Only notables are stored, and their number follows the tier, not the
/// population.
#[test]
fn few_people_are_stored() {
    for (tier, people, stored) in [
        (Tier::Hamlet, 60, 2..=4),
        (Tier::Village, 420, 6..=12),
        (Tier::Town, 2_400, 20..=60),
        (Tier::City, 20_000, 60..=200),
    ] {
        let (profile, buildings) = place(tier, people, 130, "southern", &[]);
        let p = generate_population(SEED, &profile, &buildings).unwrap();
        assert!(stored.contains(&p.npcs.len()), "{tier:?}: {}", p.npcs.len());
        assert!(p.npcs.iter().all(|n| n.notable && n.sheet.level() > 0));
    }
}

fn slot(kind: &str, title: &str) -> NotableSlot {
    NotableSlot {
        id: format!("r1.{kind}"),
        kind: kind.into(),
        title: title.into(),
        building: None,
        given_name: None,
        family_name: None,
        female: None,
    }
}

/// Rank is that of the job in the tier, raised to the office's; wealth stays
/// in the rank's band.
fn check_rank(n: &Npc, tier: Tier, offices: &[NotableSlot]) {
    let held = offices.iter().find(|s| s.title == n.job.title);
    let office = held.and_then(|s| office_rank(&s.kind, tier).unwrap());
    assert_eq!(
        Some(n.social_rank),
        office.max(job_rank(&n.job.key, tier).ok())
    );
    if n.job.category != JobCategory::Dependent {
        let [low, high] = lifestyle_band(n.social_rank).unwrap().unwrap();
        assert!((low..=high).contains(&n.lifestyle), "{n:?}");
    }
}

#[test]
fn rank_follows_job_tier_and_office() {
    for (profile, buildings) in [hamlet(), village(), town()] {
        for n in everyone(&Generator::new(SEED, &profile, &buildings).unwrap()) {
            check_rank(&n, profile.tier, &[]);
        }
    }
    for (job, tier, rank) in [
        ("smith", Tier::Village, SocialRank::Tradesfolk),
        ("smith", Tier::City, SocialRank::Master),
        ("farmer", Tier::City, SocialRank::Labourer),
        ("lord", Tier::Village, SocialRank::Gentry),
        ("lord", Tier::Town, SocialRank::Noble),
    ] {
        assert_eq!(job_rank(job, tier).unwrap(), rank, "{job} in a {tier:?}");
    }
}

/// An office's holder stands in for the official it covers, so a small place
/// never has two (logic/13 §npc-notables).
#[test]
fn an_office_replaces_its_official() {
    let cases = [
        (hamlet(), "elder", ["headman", "elder"]),
        (village(), "reeve", ["reeve", "headman"]),
    ];
    for ((profile, buildings), office, replaced) in cases {
        let slots = [slot(office, "Keeper of the Moot")];
        let g = Generator::with_notables(SEED, &profile, &buildings, &slots).unwrap();
        let stored = g.population().unwrap().npcs;
        let civic = |n: &&Npc| {
            let holds = slots
                .iter()
                .any(|s| s.title == n.job.title && civic_office(&s.kind).unwrap());
            holds || n.job.category == JobCategory::Government
        };
        let cap = civic_cap(profile.tier).unwrap() as usize;
        assert!((1..=cap).contains(&stored.iter().filter(civic).count()));
        assert!(stored.iter().any(|n| n.job.title == slots[0].title));
        assert!(!stored
            .iter()
            .any(|n| replaced.contains(&n.job.key.as_str())));
        stored
            .iter()
            .for_each(|n| check_rank(n, profile.tier, &slots));
    }
}

/// A slot binds to its building and carries the name history gave.
#[test]
fn a_named_office_holder_keeps_name_and_workplace() {
    let (profile, buildings) = town();
    let mut temple = buildings
        .iter()
        .filter(|b| b.function == BuildingFunction::Temple);
    let priest = NotableSlot {
        building: Some(temple.next().unwrap().id),
        given_name: Some("Aldric".into()),
        family_name: Some("Varnhold".into()),
        female: Some(true),
        ..slot("high_priest", "High Priest")
    };
    let slots = [priest];
    let g = Generator::with_notables(SEED, &profile, &buildings, &slots).unwrap();
    let stored = g.population().unwrap().npcs;
    let n = stored
        .iter()
        .find(|n| n.job.title == "High Priest")
        .unwrap();
    assert_eq!(n.name.full(), "Aldric Varnhold");
    assert_eq!(n.workplace_building, slots[0].building);
    assert_eq!(serde_json::json!(n.sex), "female");
}

/// `npc` and `commoner` rebuild exactly the person the population holds.
#[test]
fn anyone_can_be_regenerated() {
    let (profile, buildings) = town();
    let g = Generator::new(SEED, &profile, &buildings).unwrap();
    let population = g.population().unwrap();
    for id in g.ids().step_by(97).chain(g.notable_ids().take(5)) {
        let (home, index) = g.locate(id).unwrap();
        let known = g.npc(id).unwrap();
        assert_eq!(population.job_of(id), Some(&*known.job.key));
        assert_eq!(npc(SEED, &profile, &buildings, id).unwrap(), known);
        assert_eq!(
            commoner(SEED, &profile, &buildings, home, index).unwrap(),
            known
        );
    }
    let absent = [
        NpcId::from_parts(profile.id, buildings[0].id, 9_999),
        NpcId::from_parts(SettlementId(99), buildings[0].id, 0),
    ];
    for id in absent {
        assert_eq!(g.npc(id), Err(NpcError::UnknownNpc(id)));
    }
}

#[test]
fn impossible_settlements_are_refused() {
    let (mut profile, mut buildings) = hamlet();
    let refused = |p: &_, b: &[_]| generate_population(SEED, p, b).unwrap_err();
    profile.population = 100_000;
    let crowded = refused(&profile, &buildings);
    assert!(matches!(crowded, NpcError::NotEnoughHousing { .. }));
    profile.population = 60;
    buildings.push(buildings[0].clone());
    assert_eq!(
        refused(&profile, &buildings),
        NpcError::DuplicateBuilding(buildings[0].id)
    );
    let stranger = buildings.last_mut().unwrap();
    (stranger.id, stranger.settlement_id) = (BuildingId(999), SettlementId(99));
    let foreign = refused(&profile, &buildings);
    assert!(matches!(foreign, NpcError::ForeignBuilding { .. }));
}

/// A city of 9,000 mixes ancestries, with a human majority.
#[test]
fn cities_mix_ancestries() {
    let (profile, buildings) = city();
    let people = everyone(&Generator::new(SEED, &profile, &buildings).unwrap());
    let ancestries: BTreeSet<_> = people.iter().map(|n| &n.ancestry).collect();
    let humans = people.iter().filter(|n| n.ancestry == "human").count();
    assert!(ancestries.len() >= 6 && humans * 2 > people.len());
}
