//! One NPC from a few optional inputs, and the catalogue of what may be asked
//! (logic/13 §npc-generate-one, §npc-occupations).

use crate::keys;
use serde_json::{json, Value};
use tektomancer_npc::{generate_one, occupations, sample, Npc, NpcError, OccupationKind};
use tektomancer_npc::{SettlementFunction, SocialRank, Tier};

/// Asks for a person as `POST /v1/npc/generate` does.
fn ask(request: Value) -> Result<Npc, NpcError> {
    generate_one(42, &serde_json::from_value(request).unwrap())
}

/// The catalogue lists exactly the tiers and ranks a key generates in.
#[test]
fn the_catalogue_is_what_generates() {
    let all = occupations().unwrap();
    assert_eq!(all.len(), 96 + 21);
    for o in &all {
        let job = o.kind == OccupationKind::Job;
        let kind = if job { "job" } else { "office" };
        for tier in Tier::ALL {
            let made = |rank| ask(json!({ kind: o.key, "tier": tier, "rank": rank }));
            let Some(listed) = o.tiers.iter().find(|t| t.tier == tier) else {
                let refused = made(None::<SocialRank>);
                assert!(matches!(refused, Err(NpcError::Unreachable(_))), "{o:?}");
                continue;
            };
            if job {
                let npc = made(Some(listed.rank)).unwrap();
                assert_eq!((&npc.job.key, npc.social_rank), (&o.key, listed.rank));
            } else {
                // A holder ranks at the higher of the office and their job.
                let npc = made(None).unwrap();
                assert!(npc.notable && npc.social_rank >= listed.rank, "{o:?}");
            }
        }
    }
}

#[test]
fn every_filter_holds() {
    for ancestry in keys("srd/races.json") {
        let npc = ask(json!({ "ancestry": ancestry, "job": "smith" })).unwrap();
        assert_eq!((npc.ancestry, npc.job.key), (ancestry, "smith".to_owned()));
    }
    for seed in 0..6 {
        for sex in ["female", "male"] {
            let npc = ask(json!({ "seed": seed, "sex": sex, "job": "innkeeper" })).unwrap();
            assert_eq!(json!(npc.sex), sex);
        }
        for notable in [true, false] {
            let npc = ask(json!({ "seed": seed, "notable": notable })).unwrap();
            assert_eq!(npc.notable, notable);
        }
    }
}

/// A stranger belongs to no real settlement, so nothing about them points
/// into one; the salt and the world seed make them someone else.
#[test]
fn a_person_stands_alone() {
    let smith = |seed| ask(json!({ "seed": seed, "job": "journeyman_smith" })).unwrap();
    let npc = smith(7);
    assert!(npc.relationships.is_empty() && npc.employer.is_none());
    assert_eq!(npc.workplace_building, None);
    assert_ne!(npc, smith(8));
    let request = serde_json::from_value(json!({ "seed": 7, "job": "journeyman_smith" }));
    assert_ne!(npc, generate_one(43, &request.unwrap()).unwrap());
}

#[test]
fn a_borrowed_settlement_lends_its_context() {
    let port = [SettlementFunction::Port];
    let mut place = sample::profile(9, "Saltmarch", Tier::Town, 2_400, &port, 130, "coastal");
    place.ancestry_mix = Some([("halfling".to_owned(), 1)].into());
    let npc = ask(json!({ "settlement": place, "job": "mayor" })).unwrap();
    assert_eq!(npc.ancestry, "halfling");
    assert_eq!(npc.social_rank, SocialRank::Gentry);
    // A tier of its own overrides the borrowed one: villages have no mayor.
    let refused = ask(json!({ "settlement": place, "job": "mayor", "tier": "village" }));
    assert!(matches!(refused, Err(NpcError::Unreachable(_))));
}

#[test]
fn refusals_say_why() {
    for (what, key) in [
        ("job", "astronaut"),
        ("ancestry", "ogre"),
        ("office", "emperor"),
        ("culture", "lunar"),
    ] {
        let refused = ask(json!({ what: key })).unwrap_err();
        assert!(refused.to_string().starts_with(&format!("unknown {what}")));
        assert!(refused.to_string().contains("; valid: "), "{refused}");
    }
    for request in [
        json!({ "job": "smith", "rank": "noble" }),
        json!({ "job": "mayor", "tier": "hamlet" }),
        json!({ "tier": "hamlet", "rank": "noble" }),
    ] {
        let refused = ask(request).unwrap_err();
        assert!(matches!(refused, NpcError::Unreachable(_)), "{refused}");
    }
    let nobody = ask(json!({ "job": "farmhand", "notable": true })).unwrap_err();
    assert!(matches!(nobody, NpcError::Unsatisfiable(_)), "{nobody}");
}
