//! Naming languages: pinned names per culture and kind, and the rules every
//! name keeps.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../../tests/support/gate.rs"]
mod gate;
#[path = "../../../tests/support/golden.rs"]
mod golden;

use serde::Serialize;
use serde_json::{from_value, json, to_value};
use std::collections::BTreeSet;
use tektomancer_names::filter::Blocklist;
use tektomancer_names::meaning::{Class, ALL};
use tektomancer_names::phoneme::Ph;
use tektomancer_names::scope::skeleton;
use tektomancer_names::{
    given_name, person_name, place_name, DialectMap, FamilyCtx, FamilyStyle, Language, Meaning,
    Name, NameScope, Options, PlaceKind, PlaceSpec, Preset, Sex, SiteTag, Tongue,
};

const KINDS: &str = "hamlet village town city fort abbey port mine river stream lake mountain \
                     hill forest marsh pass bay island cape vale region realm sea";
const TAGS: &str = "ford bridge_site harbour estuary ore river arable coast forest marsh hill \
                    confluence";

fn kinds() -> Vec<PlaceKind> {
    KINDS
        .split_whitespace()
        .map(|k| PlaceKind::from_key(k).unwrap())
        .collect()
}

fn tags() -> Vec<SiteTag> {
    TAGS.split_whitespace()
        .map(|k| SiteTag::from_key(k).unwrap())
        .collect()
}

/// The `key`th spec, walking every kind and site tag.
fn spec(key: u64) -> PlaceSpec {
    let (kinds, tags) = (kinds(), tags());
    let k = usize::try_from(key).unwrap();
    let kind = kinds[k % kinds.len()];
    let spec = PlaceSpec::new(kind, key).tags(&[tags[k / kinds.len() % tags.len()]]);
    spec.features(&[ALL[k % ALL.len()]])
}

/// A person with each kind of family context in turn.
fn family(lang: &Language, id: u64) -> FamilyCtx {
    let mut ctx = FamilyCtx::new(id);
    let home = || place_name(lang, &spec(id));
    match id % 6 {
        1 => ctx.father = Some(given_name(lang, Sex::Male, id + 1)),
        2 => ctx.family = Some(home()),
        3 => ctx.trade = Some(Meaning::Smith),
        4 => ctx.home = Some(home()),
        5 => ctx.adult = false,
        _ => {}
    }
    ctx
}

fn sex(id: u64) -> Sex {
    if id.is_multiple_of(3) {
        Sex::Male
    } else {
        Sex::Female
    }
}

#[test]
fn pinned_names_per_culture() {
    let cases = Preset::ALL.iter().chain([&Preset::Ancient]).map(|&p| {
        let lang = Language::new(2026, p);
        let places: Vec<Name> = (0..600).map(|k| place_name(&lang, &spec(k))).collect();
        // A region and a realm derived from each capital.
        let derived: Vec<Name> = places
            .iter()
            .take(40)
            .flat_map(|capital| {
                [PlaceKind::Region, PlaceKind::Realm]
                    .map(|k| place_name(&lang, &PlaceSpec::new(k, 1).from_name(capital)))
            })
            .collect();
        let people: Vec<_> = (0..300)
            .map(|id| person_name(&lang, sex(id), &family(&lang, id)))
            .collect();
        let map = DialectMap::new(&lang, 7, 1000, 1000);
        let dialects: Vec<Name> = (0..40)
            .map(|k| {
                place_name(
                    &map.dialect_at(k * 25, 1000 - k * 20),
                    &spec(k.unsigned_abs()),
                )
            })
            .collect();
        let tongue = Tongue {
            preset: p,
            language_seed: 2026,
            substrate_seed: 3,
            dialect_seed: 4,
            width: 1000,
            height: 2000,
            x: 400,
            y: 1500,
        };
        let all = (&lang, places, derived, people, dialects, tongue.language());
        (format!("{p:?}"), serde_json::to_vec(&all).unwrap())
    });
    golden::check("cultures", cases);
}

/// Names `count` places of `kind` in one scope; every name must be new.
fn crowd(lang: &Language, kind: PlaceKind, count: u64) -> Vec<String> {
    let mut scope = NameScope::new();
    let mut seen = BTreeSet::new();
    let names = (0..count)
        .map(|key| {
            let n = scope.place_name(lang, &PlaceSpec::new(kind, key));
            // Numbered names share a skeleton by design ("II", "III").
            let last = n.native.rsplit(' ').next().unwrap();
            let numbered = last != n.native && last.chars().all(|c| "IVXLCDM".contains(c));
            let key = if numbered {
                n.native.clone()
            } else {
                skeleton(&n.native)
            };
            assert!(seen.insert(key), "repeated {}", n.native);
            assert!(!n.gloss.is_empty());
            n.native
        })
        .collect();
    assert_eq!(scope.len(), seen.len());
    names
}

/// A world has thousands of streams in one scope: past the plain names come
/// names after people, then numbers, never a repeat or a refusal.
#[test]
fn crowded_scopes_fall_back_and_never_repeat() {
    let lang = Language::new(5, Preset::Heartland);
    let cases = [
        (PlaceKind::Stream, 4000),
        (PlaceKind::Pass, 1000),
        (PlaceKind::Mountain, 1000),
        (PlaceKind::Lake, 1000),
    ]
    .map(|(kind, count)| {
        let names = crowd(&lang, kind, count);
        let numbered = names.iter().filter(|n| n.ends_with(" II")).count();
        assert!(
            numbered * 100 <= names.len(),
            "{numbered} numbered {kind:?}"
        );
        (format!("{kind:?}"), names.join("\n").into_bytes())
    });
    golden::check("crowded", cases);
}

#[test]
fn a_scope_tells_identical_and_derived_names_apart() {
    let lang = Language::new(9, Preset::Coastal);
    let mut scope = NameScope::new();
    let same = spec(1);
    let first = scope.place_name(&lang, &same);
    assert_eq!(first, place_name(&lang, &same));
    assert_ne!(
        skeleton(&scope.place_name(&lang, &same).native),
        skeleton(&first.native)
    );
    // A realm's name comes from its capital alone: every redraw is the same.
    let mut seen = BTreeSet::new();
    for key in 0..40 {
        let realm = PlaceSpec::new(PlaceKind::Realm, key).from_name(&first);
        let n = scope.place_name(&lang, &realm);
        assert!(seen.insert(n.native.clone()), "repeated {}", n.native);
    }
    for p in Preset::ALL {
        let lang = Language::new(5, p);
        let mut scope = NameScope::new();
        let mut seen = BTreeSet::new();
        for key in 0..1500 {
            let n = scope.place_name(&lang, &spec(key));
            assert!(
                seen.insert(skeleton(&n.native)),
                "{p:?} repeated {}",
                n.native
            );
        }
    }
}

/// ASCII words, apostrophes only inside, no letter three times running.
fn spellable(s: &str) -> bool {
    s.split(' ').all(|w| {
        let b = w.as_bytes();
        let letters = w.chars().all(|c| c.is_ascii_alphabetic() || c == '\'');
        let inside = !w.starts_with('\'') && !w.ends_with('\'') && !w.contains("''");
        let triple = b
            .windows(3)
            .any(|t| t[0].eq_ignore_ascii_case(&t[1]) && t[1].eq_ignore_ascii_case(&t[2]));
        !w.is_empty() && letters && inside && !triple
    })
}

/// A vowel somewhere and never four consonants in a row.
fn pronounceable(w: &[Ph]) -> bool {
    let four = w.windows(4).any(|run| run.iter().all(|p| !p.is_vowel()));
    !four && w.iter().any(|p| p.is_vowel())
}

#[test]
fn every_word_is_valid_pronounceable_and_clean() {
    let block = Blocklist::builtin();
    for p in Preset::ALL {
        for seed in 0..3 {
            let lang = Language::new(seed, p);
            let phon = &lang.phonology;
            for &m in ALL {
                let w = lang.root(m);
                let affix = m.info().class == Class::Affix;
                let ok = if affix {
                    phon.valid(w)
                } else {
                    phon.valid_root(w)
                };
                assert!(ok, "{p:?} {m:?}");
            }
            assert!(lang.name_roots.iter().all(|w| phon.valid_root(w)), "{p:?}");
            for key in 0..600 {
                let n = place_name(&lang, &spec(key));
                let said = n.pronunciation.split(['-', ' ']);
                let stressed = said.filter(|s| s.chars().any(|c| c.is_ascii_uppercase()));
                assert!(
                    phon.valid(&n.word) && pronounceable(&n.word),
                    "{p:?} {}",
                    n.native
                );
                assert!(
                    spellable(&n.native) && !block.blocks(&n.native),
                    "{p:?} {}",
                    n.native
                );
                assert!(
                    stressed.count() >= 1 && !n.literal.is_empty(),
                    "{p:?} {}",
                    n.native
                );
                let person = person_name(&lang, sex(key), &family(&lang, key));
                assert!(phon.valid(&person.given.word), "{p:?} {}", person.full);
                assert!(spellable(&person.full), "{p:?} {}", person.full);
            }
        }
    }
}

#[test]
fn roots_stay_unblocked_and_distinct_under_harsh_blocklists() {
    let mut block = Blocklist::builtin().clone();
    for fragment in ["a", "e", "i"] {
        block.add_fragment(fragment);
    }
    for (seed, preset) in [
        (1, Preset::Heartland),
        (7, Preset::Highland),
        (9, Preset::Southern),
    ] {
        let opts = Options {
            substrate_seed: None,
            blocklist: Some(block.clone()),
        };
        let lang = Language::with_options(seed, preset, &opts);
        let mut seen = BTreeSet::new();
        for root in lang.lexicon.iter().chain(&lang.name_roots) {
            let s = lang.ortho.render(root);
            assert!(
                !block.blocks(&s) && seen.insert(s.clone()),
                "{preset:?} {s}"
            );
        }
    }
}

#[test]
fn blocklist_refuses_words_and_fragments() {
    let mut list = Blocklist::builtin().clone();
    let blocked = |list: &Blocklist, name| (name, list.blocks(name));
    for case in [
        ("Tit", true),
        ("Titharen", false),
        ("Mashitor", true),
        ("Dun Mordor", true),
        ("Kelmarton", false),
        ("Kelmar", false),
    ] {
        assert_eq!(blocked(&list, case.0), case);
    }
    list.extend_from_str("# local\nkelmar\n*zzq\n");
    assert!(list.blocks("kelmar") && list.blocks("Buzzqa"));
    // A name added to a language's list is no longer given out.
    let spec = spec(4);
    let first = place_name(&Language::new(21, Preset::Southern), &spec);
    let mut list = Blocklist::builtin().clone();
    list.add_word(&first.native);
    let opts = Options {
        blocklist: Some(list),
        ..Options::default()
    };
    let strict = Language::with_options(21, Preset::Southern, &opts);
    assert_ne!(place_name(&strict, &spec).native, first.native);
}

fn text<T: Serialize>(v: &T) -> String {
    to_value(v).unwrap().as_str().unwrap().to_owned()
}

#[test]
fn enums_serialise_as_the_keys_tektomancer_uses() {
    assert_eq!(
        [
            text(&PlaceKind::Village),
            text(&Sex::Female),
            text(&FamilyStyle::Patronymic)
        ],
        ["village", "female", "patronymic"]
    );
    for k in KINDS.split_whitespace() {
        assert_eq!(text(&PlaceKind::from_key(k).unwrap()), k);
    }
    for k in TAGS.split_whitespace() {
        let tag: SiteTag = from_value(json!(k)).unwrap();
        assert_eq!((SiteTag::from_key(k), text(&tag).as_str()), (Some(tag), k));
    }
    for p in Preset::ALL {
        assert_eq!(text(&p), p.key());
        assert_eq!(Preset::from_key(p.key()).ok(), Some(p));
    }
    for &m in ALL {
        assert_eq!(Meaning::from_key(&text(&m)), Some(m));
    }
    assert_eq!(Meaning::from_key("Blacksmith"), Some(Meaning::Smith));
    assert_eq!(PlaceKind::from_key("gulf"), Some(PlaceKind::Sea));
    assert_eq!(Preset::from_key("Half-Orc").ok(), Some(Preset::Orcish));
    assert!(Preset::from_key("martian").is_err());
}

/// Keys, ids and seeds are JSON strings; numbers are still read.
#[test]
fn saved_values_round_trip_with_string_ids() {
    let max = u64::MAX.to_string();
    let spec = PlaceSpec::new(PlaceKind::Village, u64::MAX);
    let lang = Language::new(u64::MAX, Preset::Heartland);
    let tongue = Tongue {
        preset: Preset::Heartland,
        language_seed: u64::MAX,
        substrate_seed: 3,
        dialect_seed: 4,
        width: 1000,
        height: 2000,
        x: 400,
        y: 1500,
    };
    let mut saved = to_value(&spec).unwrap();
    assert_eq!(saved["key"], json!(max));
    assert_eq!(
        to_value(FamilyCtx::new(u64::MAX)).unwrap()["id"],
        json!(max)
    );
    assert_eq!(to_value(&lang).unwrap()["seed"], json!(max));
    assert_eq!(to_value(&tongue).unwrap()["language_seed"], json!(max));
    saved["key"] = 7.into();
    assert_eq!(from_value::<PlaceSpec>(saved).unwrap().key, 7);
    assert_eq!(
        from_value::<Language>(to_value(&lang).unwrap()).unwrap(),
        lang
    );
    assert_eq!(
        from_value::<Tongue>(to_value(&tongue).unwrap()).unwrap(),
        tongue
    );
    let mut scope = NameScope::new();
    let name = scope.place_name(&lang, &spec);
    assert_eq!(from_value::<Name>(to_value(&name).unwrap()).unwrap(), name);
    assert_eq!(
        from_value::<NameScope>(to_value(&scope).unwrap()).unwrap(),
        scope
    );
    // Extreme coordinates must not overflow the side test of an isogloss.
    let map = DialectMap::new(&lang, 4, 500, 500);
    let _ = (
        map.dialect_at(i64::MIN, i64::MAX),
        map.dialect_at(i64::MAX, i64::MIN),
    );
}

#[test]
#[ignore = "release gate"]
fn gate_names_100k() {
    let langs: Vec<Language> = Preset::ALL.iter().map(|&p| Language::new(77, p)).collect();
    let tags = [
        SiteTag::Ford,
        SiteTag::Harbour,
        SiteTag::Forest,
        SiteTag::Hill,
    ];
    gate::gate("names_100k", 1_000, || {
        for i in 0..100_000_u64 {
            let lang = &langs[(i % 13) as usize];
            if i % 2 == 0 {
                let spec = PlaceSpec::new(PlaceKind::Village, i).tags(&[tags[(i % 4) as usize]]);
                assert!(!place_name(lang, &spec).native.is_empty());
            } else {
                let sex = if i % 4 == 1 { Sex::Female } else { Sex::Male };
                assert!(!person_name(lang, sex, &FamilyCtx::new(i)).full.is_empty());
            }
        }
    });
}
