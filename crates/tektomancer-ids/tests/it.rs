//! What every crate must agree on: hashes, ids, keys and portable maths.
#![allow(clippy::unwrap_used)]

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{from_value, json, to_value, Value};
use tektomancer_ids::hash::{digest_words, hash2, hash3};
use tektomancer_ids::pmath::{acos, atan2, cos, exp, hypot, ln, sin, sin_cos};
use tektomancer_ids::{digest, hash, mix, plane, subseed, tag, u64_str, SplitMix64};
use tektomancer_ids::{
    Biome, BuildingFunction, BuildingId, Cover, Craft, LandUse, NpcId, RoadClass,
};
use tektomancer_ids::{SettlementFunction, SettlementId, Tier};

/// Saved worlds depend on these: a new value here breaks them.
#[test]
fn hashes_are_frozen() {
    assert_eq!(mix(0), 0xE220_A839_7B1D_CDAF);
    assert_eq!(tag(""), 0xCBF2_9CE4_8422_2325);
    assert_eq!(tag("a"), 0xAF63_DC4C_8601_EC8C);
    assert_eq!(hash(42, tag("edge.river"), &[3, -4]), 0x1C7C_1503_463A_2656);
    assert_eq!(subseed(42, "npc", &[7, 9]), 0x1A48_D9DC_3581_6BF9);
    assert_eq!(digest_words(&[b"arda", b"-ids"])[0], 0x2F21_9D21_2A46_A6E4);
    assert_eq!(digest(&[b"arda", b"-ids"]), digest(&[b"arda-ids"]));
    assert_eq!(hash2(42, 7, -5, 17), hash(42, 7, &[-5, 17]));
    assert_eq!(hash3(42, 7, 1, 2, -3), hash(42, 7, &[1, 2, -3]));
    let mut rng = SplitMix64::new(0);
    assert_eq!(rng.next_u64(), mix(0));
    assert_eq!(rng.next_u64(), SplitMix64::after_first(0).next_u64());
    let mut rng = SplitMix64::new(7);
    assert_eq!([(); 5].map(|()| rng.below(1000)), [389, 16, 900, 582, 452]);
    assert_eq!(
        [(); 5].map(|()| rng.below_rem(1000)),
        [305, 798, 182, 985, 425]
    );
    let before = rng.clone().next_u64();
    assert_eq!(
        (rng.below(0), rng.below_rem(0), rng.next_u64()),
        (0, 0, before)
    );
}

/// Checks that each key is the value's JSON form.
fn keys<T>(all: &[T], key: fn(T) -> &'static str) -> usize
where
    T: Copy + PartialEq + Serialize + DeserializeOwned,
{
    for &value in all {
        assert_eq!(to_value(value).unwrap(), key(value));
        assert!(from_value::<T>(json!(key(value))).unwrap() == value);
    }
    all.len()
}

#[test]
fn keys_are_the_json_names() {
    assert_eq!(keys(&Biome::ALL, Biome::key), 9);
    assert_eq!(keys(&Cover::ALL, Cover::key), 4);
    assert_eq!(keys(&Craft::ALL, Craft::key), 12);
    assert_eq!(keys(&LandUse::ALL, LandUse::key), 11);
    assert_eq!(keys(&RoadClass::ALL, RoadClass::key), 5);
    assert_eq!(keys(&Tier::ALL, Tier::key), 4);
    keys(&SettlementFunction::ALL, SettlementFunction::key);
    keys(&BuildingFunction::ALL, BuildingFunction::key);
    // Names of older files.
    assert_eq!(from_value::<Cover>(json!("full")).unwrap(), Cover::Total);
    assert_eq!(
        from_value::<LandUse>(json!("arable")).unwrap(),
        LandUse::Field
    );
    assert_eq!(
        BuildingFunction::from_key("mill"),
        Some(BuildingFunction::Mill)
    );
    assert_eq!(BuildingFunction::from_key("castle"), None);
    assert_eq!(BuildingFunction::MarketHall.tag(), "function:market_hall");
    assert_eq!(Craft::Weaving.tag(), "craft:weaving");
}

/// The codes of the land-use and road rasters.
#[test]
fn raster_codes_follow_the_list() {
    for (code, class) in (0..).zip(LandUse::ALL) {
        assert_eq!(
            (class.code(), LandUse::from_code(code)),
            (code, Some(class))
        );
    }
    for (code, class) in (0..).zip(RoadClass::ALL) {
        assert_eq!(
            (class.code(), RoadClass::from_code(code)),
            (code, Some(class))
        );
    }
    assert_eq!(
        (LandUse::from_code(11), RoadClass::from_code(5)),
        (None, None)
    );
    // The larger road wins a shared cell; a footpath is the smallest.
    assert_eq!(RoadClass::ROADS.map(RoadClass::rank), [4, 3, 2, 1]);
    assert_eq!(RoadClass::Footpath.max_code(RoadClass::Highway.code()), 3);
    assert_eq!(RoadClass::Road.max_code(RoadClass::Footpath.code()), 2);
    assert_eq!(RoadClass::Track.max_code(0), 1);
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Fields {
    #[serde(with = "u64_str")]
    one: u64,
    #[serde(default, with = "u64_str::opt")]
    maybe: Option<u64>,
    #[serde(with = "u64_str::vec")]
    many: Vec<u64>,
}

/// Ids and seeds are JSON strings, since a JavaScript number holds 53 bits;
/// a number still reads.
#[test]
fn ids_travel_as_strings() {
    let max = "18446744073709551615";
    let fields = json!({ "one": max, "maybe": "7", "many": ["1", max] });
    let read: Fields = from_value(fields.clone()).unwrap();
    assert_eq!(
        (read.one, read.maybe, &read.many[..]),
        (u64::MAX, Some(7), &[1, u64::MAX][..])
    );
    assert_eq!(to_value(read).unwrap(), fields);
    assert_eq!(to_value(SettlementId(u64::MAX)).unwrap(), max);
    assert_eq!(from_value::<BuildingId>(json!(12)).unwrap(), BuildingId(12));
    assert_eq!("12".parse::<NpcId>().unwrap().to_string(), "12");
    let bad: [Value; 5] = [json!(-1), json!("-1"), json!("x1"), json!(1.5), json!(null)];
    for value in bad {
        assert!(
            from_value::<SettlementId>(value.clone()).is_err(),
            "{value}"
        );
    }
}

#[test]
fn derived_ids_differ_by_every_part() {
    let farm = BuildingId::rural(10, -3);
    assert!(farm.is_rural() && !BuildingId(12).is_rural());
    assert_ne!(farm, BuildingId::rural(-3, 10));
    let id = |s, b, n| NpcId::from_parts(SettlementId(s), BuildingId(b), n);
    let ids = [id(2, 3, 4), id(2, 3, 5), id(3, 2, 4), id(2, 4, 4)];
    assert!((1..4).all(|k| !ids[..k].contains(&ids[k])));
}

/// The maths rounds the same on every platform (the digest) and stays close
/// to the standard library.
#[test]
fn maths_is_portable() {
    let mut bits = Vec::new();
    let mut near = |ours: f64, std: f64, slack: f64| {
        assert!((ours - std).abs() <= slack, "{ours} {std}");
        bits.extend(ours.to_bits().to_le_bytes());
    };
    for i in -2_000..2_000 {
        let x = f64::from(i) * 0.013_7;
        near(sin(x), x.sin(), 1e-14);
        near(cos(x), x.cos(), 1e-14);
        near(exp(x / 10.0), (x / 10.0).exp(), 1e-10);
        near(atan2(x, 3.0 - x), x.atan2(3.0 - x), 1e-14);
        near(acos(x / 30.0), (x / 30.0).acos(), 1e-13);
        near(ln(x.abs() + 0.01), (x.abs() + 0.01).ln(), 1e-12);
        near(hypot(x, 4.0), x.hypot(4.0), 1e-13);
    }
    assert_eq!(sin_cos(1.0), (sin(1.0), cos(1.0)));
    let digest = blake3::hash(&bits).to_hex();
    assert_eq!(&digest[..16], "79893d922536919b");
}

#[test]
fn plane_geometry() {
    let (a, b) = ([4.0, 1.0], [1.0, 5.0]);
    assert_eq!(
        [plane::sub(a, b), plane::perp(b)],
        [[3.0, -4.0], [-5.0, 1.0]]
    );
    assert_eq!(
        [plane::dot(a, b), plane::cross(a, b), plane::dist(a, b)],
        [9.0, 19.0, 5.0]
    );
    assert_eq!(plane::lerp(a, b, 0.25), [3.25, 2.0]);
    let (a, b) = ([0.0, 0.0], [10.0, 0.0]);
    // The foot of a perpendicular stays on its segment.
    let feet = [[5.0, 3.0], [-4.0, 1.0], [14.0, 1.0]].map(|p| plane::foot(p, a, b));
    assert_eq!(feet, [0.5, 0.0, 1.0]);
    assert_eq!(plane::foot([1.0, 1.0], a, a), 0.0);
    assert_eq!(plane::unit(a), [1.0, 0.0]);
    assert_eq!(plane::unit([0.0, 4.0]), [0.0, 1.0]);
    let points = [[1.0, 5.0], [-2.0, 7.0], [0.0, 6.0]];
    assert_eq!(plane::bounds(&points), [-2.0, 5.0, 1.0, 7.0]);
}
