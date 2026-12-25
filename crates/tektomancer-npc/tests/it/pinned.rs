//! Digests of whole outputs: a changed person, home, tie or sheet shows here.

use crate::{city, everyone, golden, hamlet, keys, port, town, village, SEED};
use tektomancer_npc::rng::SeedKey;
use tektomancer_npc::sheet::class_sheet;
use tektomancer_npc::{
    generate_one, occupations, Generator, Lifestyle, OccupationKind, OneRequest,
};
use tektomancer_npc::{SettlementId, Sex};

#[test]
fn settlements() {
    let places = [hamlet(), village(), town(), port(), city()];
    let cases = places.map(|(profile, mut buildings)| {
        let g = Generator::new(SEED, &profile, &buildings).unwrap();
        let all = (g.population().unwrap(), everyone(&g));
        // The order the buildings arrive in does not matter.
        buildings.reverse();
        let reversed = Generator::new(SEED, &profile, &buildings).unwrap();
        assert_eq!(reversed.population().unwrap(), all.0);
        (profile.name.clone(), serde_json::to_vec(&all).unwrap())
    });
    golden::check("settlements", cases);
}

/// Every class at every level for every ancestry.
#[test]
fn class_sheets() {
    let wealth = [
        Lifestyle::Poor,
        Lifestyle::Comfortable,
        Lifestyle::Aristocratic,
    ];
    let races = keys("srd/races.json");
    let cases = keys("srd/classes.json").into_iter().map(|class| {
        let mut sheets = Vec::new();
        for race in &races {
            for level in 1..=20 {
                let key = SeedKey::settlement(u64::from(level), SettlementId(7));
                let lifestyle = wealth[usize::from(level) % 3];
                sheets.push(class_sheet(&class, race, level, "military", lifestyle, key).unwrap());
            }
        }
        (class, serde_json::to_vec(&sheets).unwrap())
    });
    golden::check("class_sheets", cases);
}

/// One person per job, office and ancestry, of each sex.
#[test]
fn single_people() {
    let mut requests = Vec::new();
    for o in occupations().unwrap() {
        let key = Some(o.key.clone());
        requests.push(match o.kind {
            OccupationKind::Job => OneRequest {
                job: key,
                ..OneRequest::default()
            },
            OccupationKind::Office => OneRequest {
                office: key,
                ..OneRequest::default()
            },
        });
    }
    requests.extend(keys("srd/races.json").into_iter().map(|race| OneRequest {
        ancestry: Some(race),
        ..OneRequest::default()
    }));
    let cases = [Sex::Female, Sex::Male].map(|sex| {
        let one = |r: &OneRequest| {
            let sex = Some(sex);
            generate_one(42, &OneRequest { sex, ..r.clone() }).unwrap()
        };
        let people: Vec<_> = requests.iter().map(one).collect();
        (format!("{sex:?}"), serde_json::to_vec(&people).unwrap())
    });
    golden::check("single_people", cases);
}
