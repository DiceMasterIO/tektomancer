//! The settlement stage's JSON loads as is; inconsistent worlds are refused.

use crate::golden;
use crate::temp::Temp;
use serde_json::{from_value, json, Value};
use tektomancer_society::input::{BuildingSpec, RoadClass, WorldSettlements};
use tektomancer_society::output::{to_json, write_json};
use tektomancer_society::{simulate_society, Society, SocietyError};

/// Three places in one realm, ids as strings or numbers.
fn sample() -> Value {
    let place = |id: Value, name, tier, population: u32, x: i64, culture, biome, buildings| {
        json!({"id": id, "name": name, "tier": tier, "population": population,
            "functions": ["farming", "market"], "wealth": 80, "culture": culture,
            "realm_id": "7", "biome": biome, "coastal": false, "riverine": false,
            "x_m": x, "y_m": x, "buildings": buildings})
    };
    let mut oakford = place(
        json!("1"),
        "Oakford",
        "town",
        1800,
        10_000,
        "heartland",
        "temperate",
        json!({"house": 300, "temple": 1, "inn": 1, "smithy": 1, "keep": 1,
            "guardhouse": 1, "market_hall": 1, "workshop": 4}),
    );
    oakford["site_tags"] = json!(["ford", "river"]);
    oakford["history"] = json!("Grew at the ford of the Wend.");
    let ashby = place(
        json!(2),
        "Ashby",
        "village",
        300,
        16_000,
        "heartland",
        "temperate_forest",
        json!({"farmhouse": 30, "cottage": 30, "shrine": 1, "tavern": 1, "smithy": 1}),
    );
    let hollin = place(
        json!("3"),
        "Hollin",
        "hamlet",
        40,
        20_000,
        "unknown-culture",
        "boreal_forest",
        json!({"farmhouse": 6}),
    );
    json!({"format_version": 1, "settlements": [oakford, ashby, hollin],
        "roads": [
            {"id": "18446744073709551615", "class": "road", "from": "1", "to": "2", "length_m": 8000},
            {"id": 2, "class": "track", "from": "2", "to": "3", "length_m": 9000},
            {"id": 3, "class": "none", "from": "3", "to_edge": "east", "length_m": 5000}],
        "realms": [{"id": "7", "name": "Wendmark", "seat": "1", "settlements": ["1", "2", "3"]}]})
}

fn world() -> WorldSettlements {
    from_value(sample()).unwrap()
}

fn building(id: u64, settlement_id: u64, function: &str) -> BuildingSpec {
    BuildingSpec {
        id,
        settlement_id,
        function: function.to_owned(),
        tags: vec![],
    }
}

#[test]
fn settlement_stage_json_loads_and_simulates() {
    let w = world();
    assert_eq!(
        (w.roads[0].id, w.roads[2].class),
        (u64::MAX, RoadClass::None)
    );
    assert_eq!(w.realms[0].members, [1, 2, 3]);
    let mut built = w.clone();
    built.buildings = vec![
        building(900, 2, "temple"),
        building(901, 2, "farmhouse"),
        BuildingSpec {
            tags: vec!["craft:weaver".into()],
            ..building(902, 2, "workshop")
        },
    ];
    let mut stray = w.clone();
    stray.realms[0].members.clear();
    stray.settlements[2].realm_id = 8;
    let cases = [("sample", w), ("buildings", built), ("stray realm", stray)].map(|(case, w)| {
        let s = simulate_society(9, &w).unwrap();
        (case.to_owned(), s)
    });
    let [_, (_, built), (_, stray)] = &cases;
    let ashby = &built.settlements[1];
    let ids: Vec<u64> = ashby.buildings.iter().map(|b| b.id).collect();
    assert_eq!(
        (ids, ashby.buildings[2].craft()),
        (vec![900, 901, 902], Some("weaver"))
    );
    assert_eq!(
        stray.realms.len(),
        2,
        "a realm missing from the file is derived"
    );
    let text = |s: &Society| to_json(s).unwrap().into_bytes();
    golden::check("inputs", cases.map(|(case, s)| (case, text(&s))));
}

#[test]
fn inconsistent_worlds_are_refused() {
    type Damage = fn(&mut WorldSettlements);
    let cases: [(&str, Damage); 8] = [
        ("duplicate settlement", |w| w.settlements[1].id = 1),
        ("unknown seat", |w| w.realms[0].seat = 99),
        ("unknown road end", |w| w.roads[0].to = Some(99)),
        ("unknown biome", |w| {
            w.settlements[0].biome = "temperate forest".into();
        }),
        ("member list", |w| w.realms[0].members = vec![1, 2]),
        // Each derived building is built: this would exhaust memory.
        ("four billion houses", |w| {
            w.settlements[2]
                .buildings
                .insert("farmhouse".into(), 4_000_000_000);
        }),
        ("duplicate building", |w| {
            w.buildings = vec![building(5, 2, "house"); 2];
        }),
        ("orphan building", |w| {
            w.buildings = vec![building(5, 99, "house")];
        }),
    ];
    for (case, damage) in cases {
        let mut w = world();
        damage(&mut w);
        let got = simulate_society(9, &w);
        assert!(matches!(got, Err(SocietyError::Input(_))), "{case}");
    }
}

/// Ids and seeds are JSON strings and the written file reads back.
#[test]
fn society_json_uses_string_ids_and_round_trips() {
    let s = simulate_society(9, &world()).unwrap();
    let dir = Temp::new();
    let path = dir.join("made/society.json");
    write_json(&s, &path).unwrap();
    let text = std::fs::read_to_string(path).unwrap();
    assert_eq!(
        from_value::<Society>(serde_json::from_str(&text).unwrap()).unwrap(),
        s
    );
    let v: Value = serde_json::from_str(&text).unwrap();
    for id in [
        &v["seed"],
        &v["settlements"][0]["id"],
        &v["settlements"][0]["realm_id"],
        &v["settlements"][0]["buildings"][0]["id"],
        &v["realms"][0]["id"],
        &v["realms"][0]["seat"],
    ] {
        assert!(id.is_string(), "{id}");
    }
    assert!(!text.contains("18446744073709551615,"));
}

#[test]
fn society_directory_reads_and_refuses_other_formats() {
    let dir = Temp::new();
    let all = sample();
    let write = |version: u32| {
        for key in ["settlements", "roads", "realms"] {
            let mut file = json!({ "format_version": version });
            file[key] = all[key].clone();
            std::fs::write(dir.join(format!("{key}.json")), file.to_string()).unwrap();
        }
    };
    write(1);
    assert_eq!(WorldSettlements::read_dir(&dir).unwrap(), world());
    write(2);
    let got = WorldSettlements::read_dir(&dir);
    assert!(matches!(got, Err(SocietyError::Input(_))));
    write(1);
    std::fs::write(dir.join("realms.json"), "{").unwrap();
    let got = WorldSettlements::read_dir(&dir);
    assert!(matches!(got, Err(SocietyError::Input(_))));
    std::fs::remove_file(dir.join("realms.json")).unwrap();
    let got = WorldSettlements::read_dir(&dir);
    assert!(matches!(got, Err(SocietyError::Io { .. })));
}
