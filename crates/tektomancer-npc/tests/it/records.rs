//! The records other crates and clients exchange (vocabulary I5, I7).

use serde_json::{from_value, json, to_value};
use tektomancer_npc::input::label;
use tektomancer_npc::{Biome, BuildingFunction, BuildingId, BuildingSpec, Craft, NpcId, RealmId};
use tektomancer_npc::{SettlementId, SettlementProfile, Tier};

/// A settlement record of `tektomancer-settle` reads as a profile: its extra fields
/// are ignored, and ids are strings that may also arrive as numbers.
#[test]
fn a_settlement_record_is_a_profile() {
    let mut record = json!({
        "id": "6", "name": "Stowndcote", "tier": "village", "population": 374,
        "functions": ["farming", "fishing", "port"], "wealth": 134,
        "culture": "heartland", "realm_id": "2", "biome": "coastal",
        "coastal": true, "riverine": false, "rank": 0, "site_tags": ["harbour"],
        "buildings": {"cottage": 46},
    });
    let profile: SettlementProfile = from_value(record.clone()).unwrap();
    assert_eq!(
        (profile.id, profile.realm_id),
        (SettlementId(6), RealmId(2))
    );
    assert_eq!(
        (profile.tier, profile.biome),
        (Tier::Village, Biome::Coastal)
    );
    let written = to_value(&profile).unwrap();
    assert_eq!(
        (&written["id"], &written["realm_id"]),
        (&json!("6"), &json!("2"))
    );
    record["id"] = json!(6);
    assert_eq!(
        from_value::<SettlementProfile>(record.clone()).unwrap(),
        profile
    );
    record["biome"] = json!("boreal forest");
    assert!(from_value::<SettlementProfile>(record).is_err());
    // Too large for a JavaScript number, so it must travel as text.
    let id = NpcId::from_parts(SettlementId(u64::MAX), BuildingId((1 << 53) + 1), 7);
    assert!(to_value(id).unwrap().is_string());
    assert_eq!(from_value::<NpcId>(to_value(id).unwrap()).unwrap(), id);
}

#[test]
fn a_workshop_names_its_craft_in_a_tag() {
    let mut spec = json!({
        "id": "1", "settlement_id": "3", "function": "workshop",
        "tags": ["craft:weaving"], "capacity": 2, "workplace_slots": 3, "wealth": 90,
    });
    let workshop: BuildingSpec = from_value(spec.clone()).unwrap();
    assert_eq!(workshop.craft_tag(), Some(Craft::Weaving));
    assert_eq!(to_value(&workshop).unwrap(), spec);
    assert_eq!(
        label(workshop.function, workshop.craft_tag()),
        "weaving workshop"
    );
    spec["function"] = json!("market_hall");
    spec.as_object_mut().unwrap().remove("tags");
    let hall: BuildingSpec = from_value(spec.clone()).unwrap();
    assert_eq!(to_value(&hall).unwrap(), spec);
    assert_eq!(label(BuildingFunction::MarketHall, None), "market hall");
}
