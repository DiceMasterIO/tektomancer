//! SRD 5.1: the published numbers, and nothing but SRD content.

use crate::{everyone, port, table, village, SEED};
use serde_json::Value;
use std::collections::BTreeSet;
use tektomancer_npc::rules::{
    armor_class, class_hit_points, cr_proficiency, modifier, proficiency_bonus,
};
use tektomancer_npc::rules::{spell_attack_bonus, spell_save_dc, spell_slots, CasterKind, DexRule};
use tektomancer_npc::sheet::SheetKind;
use tektomancer_npc::Generator;

#[test]
fn the_rules_give_the_published_numbers() {
    let scores = [1, 3, 8, 9, 10, 11, 12, 15, 18, 20, 30];
    assert_eq!(scores.map(modifier), [-5, -4, -1, -1, 0, 0, 1, 2, 4, 5, 10]);
    let levels = [1, 4, 5, 8, 9, 12, 13, 16, 17, 20];
    assert_eq!(
        levels.map(proficiency_bonus),
        [2, 2, 3, 3, 4, 4, 5, 5, 6, 6]
    );
    let ratings = ["0", "1/8", "4", "5", "8", "9", "12", "13"];
    assert_eq!(ratings.map(cr_proficiency), [2, 2, 2, 3, 3, 4, 4, 5]);
    // Fighter 1, wizard 5, hill dwarf cleric 3, barbarian 4.
    assert_eq!(class_hit_points(1, 10, 2, 0), 12);
    assert_eq!(class_hit_points(5, 6, 1, 0), 27);
    assert_eq!(class_hit_points(3, 8, 3, 1), 30);
    assert_eq!(class_hit_points(4, 12, -1, 0), 29);
    // Studded leather, half plate, plate and shield, unarmoured monk.
    assert_eq!(armor_class(12, 3, DexRule::Full, false, 0), 15);
    assert_eq!(armor_class(15, 3, DexRule::Capped(2), false, 0), 17);
    assert_eq!(armor_class(18, 3, DexRule::Ignored, true, 0), 20);
    assert_eq!(armor_class(10, 2, DexRule::Full, false, 3), 15);
    assert_eq!((spell_save_dc(4, 5), spell_attack_bonus(4, 5)), (17, 9));
}

#[test]
fn spell_slots_follow_the_class_tables() {
    use CasterKind::{Full, Half, None, Pact};
    let cases: [(_, u8, &[u8]); 10] = [
        (Full, 1, &[2]),
        (Full, 5, &[4, 3, 2]),
        (Full, 20, &[4, 3, 3, 3, 3, 2, 2, 1, 1]),
        (Half, 1, &[]),
        (Half, 2, &[2]),
        (Half, 20, &[4, 3, 3, 3, 2]),
        (Pact, 1, &[1]),
        (Pact, 5, &[0, 0, 2]),
        (Pact, 17, &[0, 0, 0, 0, 4]),
        (None, 10, &[]),
    ];
    for (kind, level, slots) in cases {
        assert_eq!(spell_slots(kind, level).unwrap(), slots, "{kind:?} {level}");
    }
}

fn strings(v: &Value, out: &mut BTreeSet<String>) {
    match v {
        Value::String(s) => drop(out.insert(s.clone())),
        Value::Array(list) => list.iter().for_each(|x| strings(x, out)),
        Value::Object(map) => map.iter().for_each(|(key, x)| {
            out.insert(key.clone());
            strings(x, out);
        }),
        _ => {}
    }
}

/// Every string of the bundled tables in `data/<dir>`.
fn bundled(dir: &str) -> BTreeSet<String> {
    let path = format!("{}/data/{dir}", env!("CARGO_MANIFEST_DIR"));
    let mut out = BTreeSet::new();
    for entry in std::fs::read_dir(path).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        if name.ends_with(".json") {
            strings(&table(&format!("{dir}/{name}")), &mut out);
        }
    }
    out
}

/// A sheet names only races, classes, spells, items and stat blocks of the
/// bundled SRD tables, bar the actions the rules define themselves.
#[test]
fn sheets_draw_on_the_srd_tables() {
    let mut known = bundled("srd");
    known.extend(["Unarmed Strike", "Shield Bash"].map(String::from));
    for (profile, buildings) in [village(), port()] {
        for n in everyone(&Generator::new(SEED, &profile, &buildings).unwrap()) {
            let s = &n.sheet;
            let mut named = vec![&n.ancestry, &n.ancestry_name];
            named.extend(&n.subrace);
            match &s.kind {
                SheetKind::StatBlock { name, .. } => named.push(name),
                SheetKind::Class {
                    class, subclass, ..
                } => {
                    named.push(class);
                    named.extend(subclass);
                }
            }
            named.extend(s.equipment.iter().map(|i| &i.name).chain(&s.armor));
            named.extend(s.attacks.iter().map(|a| &a.name).chain(&s.languages));
            named.extend(
                s.spellcasting
                    .iter()
                    .flat_map(|c| &c.spells)
                    .map(|x| &x.name),
            );
            for name in named {
                assert!(known.contains(name), "{name}");
            }
        }
    }
}

/// Player's Handbook and later names that are not in SRD 5.1. The tables are
/// written by hand, so this list is an independent check on them.
#[test]
fn no_known_name_outside_the_srd_is_bundled() {
    let not_srd = "Mountain Dwarf, Wood Elf, Dark Elf, Drow, Stout Halfling, Forest Gnome, \
        Path of the Totem Warrior, College of Valor, Knowledge Domain, Light Domain, \
        Nature Domain, Tempest Domain, Trickery Domain, War Domain, Circle of the Moon, \
        Battle Master, Eldritch Knight, Way of Shadow, Way of the Four Elements, \
        Oath of the Ancients, Oath of Vengeance, Beast Master, Arcane Trickster, Wild Magic, \
        The Archfey, The Great Old One, School of Abjuration, School of Conjuration, \
        School of Divination, School of Enchantment, School of Illusion, School of Necromancy, \
        School of Transmutation, Hex, Chromatic Orb, Witch Bolt, Armor of Agathys, \
        Arms of Hadar, Hunger of Hadar, Ensnaring Strike, Hail of Thorns, Searing Smite, \
        Thunderous Smite, Wrathful Smite, Blinding Smite, Compelled Duel, Dissonant Whispers, \
        Blade Ward, Friends, Thorn Whip, Crown of Madness, Cloud of Daggers, Lightning Arrow, \
        Conjure Barrage, Booming Blade, Green-Flame Blade, Toll the Dead, Apprentice Wizard, \
        Swashbuckler, War Priest, Evoker, Master Thief";
    let mut bundled_names = bundled("srd");
    bundled_names.extend(bundled("content"));
    for name in not_srd.split(", ") {
        assert!(!bundled_names.contains(name), "{name} is not SRD content");
    }
}
