//! The library rules, one broken entry each, and the catalogue format.

use crate::{lib, parts};
use tektomancer_tactical::catalog::{self, Asset, AssetClass, Catalog, Footprint};
use tektomancer_tactical::validate::{validate, Images, Rule, Thresholds};
use tektomancer_tactical::Rgba;

const PPSQ: u32 = 128;

/// A barrel, a grass texture, the stone kit, a frost texture and a scorch
/// decal of the placeholders.
fn good() -> (Catalog, Images) {
    let (mut c, images) = parts();
    let keep = |a: &Asset| {
        a.wall.as_ref().is_some_and(|w| w.kit == "stone")
            || [
                "prop.barrel",
                "ground.grass.0",
                "effect.frost.0",
                "effect.scorch_mark.0",
            ]
            .contains(&a.id.as_str())
    };
    c.assets.retain(keep);
    let images = (c.assets.iter())
        .map(|a| (a.id.clone(), Ok(images[&a.id].clone())))
        .collect();
    (c, images)
}

fn get<'a>(c: &'a mut Catalog, id: &str) -> &'a mut Asset {
    c.assets.iter_mut().find(|a| a.id == id).unwrap()
}

fn barrel(c: &mut Catalog) -> &mut Asset {
    get(c, "prop.barrel")
}

fn set(i: &mut Images, id: &str, img: Rgba) {
    i.insert(id.into(), Ok(img));
}

/// `img` with the block of pixels at the corner set to `px`.
fn corner(mut img: Rgba, side: u32, px: [u8; 4]) -> Rgba {
    for y in 0..side {
        for x in 0..side {
            img.set(x, y, px);
        }
    }
    img
}

/// A smooth ramp: small steps inside, a jump at the wrap.
fn ramp(side: u32, alpha: bool) -> Rgba {
    let mut img = Rgba::new(side, side);
    for y in 0..side {
        for x in 0..side {
            let v = (x * 255 / side) as u8;
            img.set(x, y, [v, v, v, if alpha { v.max(1) } else { 255 }]);
        }
    }
    img
}

type Break = fn(&mut Catalog, &mut Images);
type Edit = fn(&mut Asset);

/// Broken fields of the barrel.
#[rustfmt::skip]
const BARREL: [(Edit, Rule); 12] = [
    (|a| a.class = AssetClass::Unknown, Rule::UnknownClass),
    (|a| a.tags.biome.push("moon".into()), Rule::UnknownTag),
    (|a| a.tags.culture.push("moon".into()), Rule::UnknownTag),
    (|a| a.tags.wealth.push("moon".into()), Rule::UnknownTag),
    (|a| a.tags.function.push("moon".into()), Rule::UnknownTag),
    (|a| a.licence = " ".into(), Rule::Licence),
    (|a| a.provenance.clear(), Rule::Provenance),
    (|a| a.rotations = vec![], Rule::Rotation),
    (|a| a.rotations = vec![0, 45], Rule::Rotation),
    (|a| a.rotations = vec![360], Rule::Rotation),
    (|a| a.rotations = vec![90, 90], Rule::Rotation),
    // Too many pixels for u32: an issue, not an overflow.
    (|a| a.footprint = Footprint { w: 1, h: u32::MAX }, Rule::ImageSize),
];

/// Images that replace the good one.
#[rustfmt::skip]
fn bad_images(good: &Images) -> Vec<(&'static str, Rgba, Rule)> {
    let of = |id: &str| good[id].clone().unwrap();
    let filled = |side, px| Rgba::filled(side, side, px);
    // A faint glow far from the silhouette, over 0.5 % of the pixels.
    let glow = corner(of("prop.barrel"), 10, [255, 255, 200, 40]);
    let hole = corner(of("ground.grass.0"), 1, [0; 4]);
    vec![
        ("prop.barrel", Rgba::new(PPSQ + 1, PPSQ), Rule::ImageSize),
        ("prop.barrel", Rgba::new(PPSQ, PPSQ - 1), Rule::ImageSize),
        ("prop.barrel", filled(PPSQ, [255; 4]), Rule::AlphaOpaque),
        ("prop.barrel", glow, Rule::AlphaFringe),
        ("ground.grass.0", hole, Rule::TextureAlpha),
        ("ground.grass.0", ramp(2 * PPSQ, false), Rule::TileSeam),
        ("effect.frost.0", ramp(2 * PPSQ, true), Rule::TileSeam),
        ("effect.scorch_mark.0", Rgba::new(2 * PPSQ, 2 * PPSQ), Rule::EffectAlpha),
        ("effect.scorch_mark.0", filled(2 * PPSQ, [9, 9, 9, 255]), Rule::EffectAlpha),
    ]
}

/// Every other breakage, with the entry it must name.
#[rustfmt::skip]
const OTHER: [(Break, &str, Rule); 13] = [
    (|c, _| c.format_version = 99, "<catalog>", Rule::FormatVersion),
    (|c, _| c.assets.push(c.assets[0].clone()), "<first>", Rule::DuplicateId),
    (|c, _| get(c, "ground.grass.0").ground = None, "ground.grass.0", Rule::ClassFields),
    (|c, _| barrel(c).wall = get(c, "wall.stone.run").wall.clone(), "prop.barrel", Rule::ClassFields),
    (|c, _| get(c, "wall.stone.post").wall = None, "wall.stone.post", Rule::ClassFields),
    (|c, _| get(c, "effect.frost.0").tags.free.clear(), "effect.frost.0", Rule::ClassFields),
    (|c, _| get(c, "effect.frost.0").tags.free.push("effect:decal".into()), "effect.frost.0", Rule::ClassFields),
    (|c, _| get(c, "effect.frost.0").tileable = false, "effect.frost.0", Rule::ClassFields),
    (|c, _| c.assets.retain(|a| a.id != "wall.stone.tee"), "kit:stone", Rule::WallKit),
    (|_, i| drop(i.insert("prop.barrel".into(), Err("gone".into()))), "prop.barrel", Rule::ImageMissing),
    (|_, i| drop(i.remove("prop.barrel")), "prop.barrel", Rule::ImageMissing),
    // The image matches, so only the 16-square cap can object.
    (|c, _| barrel(c).footprint = Footprint { w: 17, h: 1 }, "prop.barrel", Rule::ImageSize),
    (|c, i| {
        barrel(c).footprint = Footprint { w: 17, h: 1 };
        set(i, "prop.barrel", Rgba::new(17 * PPSQ, PPSQ));
    }, "prop.barrel", Rule::ImageSize),
];

fn issues(c: &Catalog, i: &Images) -> Vec<(String, Rule)> {
    let found = validate(c, i, &Thresholds::default());
    found.into_iter().map(|x| (x.asset, x.rule)).collect()
}

#[test]
fn each_broken_entry_raises_its_rule() {
    let (c, i) = good();
    assert_eq!(issues(&c, &i), []);
    for (n, (edit, rule)) in BARREL.iter().enumerate() {
        let (mut c, i) = good();
        edit(barrel(&mut c));
        assert_eq!(
            issues(&c, &i),
            [("prop.barrel".into(), *rule)],
            "barrel {n}"
        );
    }
    for (n, (id, img, rule)) in bad_images(&i).into_iter().enumerate() {
        let (c, mut i) = good();
        set(&mut i, id, img);
        assert_eq!(issues(&c, &i), [(id.into(), rule)], "image {n}");
    }
    for (n, (broken, asset, rule)) in OTHER.iter().enumerate() {
        let (mut c, mut i) = good();
        let asset = asset.replace("<first>", &c.assets[0].id);
        broken(&mut c, &mut i);
        assert_eq!(issues(&c, &i), [(asset, *rule)], "case {n}");
    }
}

#[test]
fn rule_names_are_published() {
    let (mut c, i) = good();
    c.assets.retain(|a| a.id != "wall.stone.tee");
    c.pixels_per_square = 0;
    let text: Vec<_> = validate(&c, &i, &Thresholds::default())
        .iter()
        .map(ToString::to_string)
        .collect();
    let has = |line: &str| text.iter().any(|t| t == line);
    assert!(
        has("<catalog>: [format_version] pixels_per_square must be positive"),
        "{text:#?}"
    );
    assert!(
        has("kit:stone: [wall_kit] missing roles [Tee]"),
        "{text:#?}"
    );
    use Rule::*;
    #[rustfmt::skip]
    let names = [
        FormatVersion,
        DuplicateId,
        UnknownClass,
        UnknownTag,
        Licence,
        Provenance,
        Rotation,
        ClassFields,
        WallKit,
        ImageMissing,
        ImageSize,
        AlphaOpaque,
        AlphaFringe,
        TextureAlpha,
        TileSeam,
        EffectAlpha,
    ]
    .map(Rule::name)
    .join(" ");
    assert_eq!(
        names,
        "format_version duplicate_id unknown_class unknown_tag licence provenance rotation \
         class_fields wall_kit image_missing image_size alpha_opaque alpha_fringe \
         texture_alpha tile_seam effect_alpha"
    );
}

const MINIMAL: &str = r#"{"format_version":1,"library":"t","library_version":"0.1",
"pixels_per_square":64,"assets":[{"id":"prop.barrel","class":"prop","image":"b.png",
"footprint":{"w":1,"h":1},"layer":"prop","provenance":"hand","licence":"CC0"}]}"#;

#[test]
fn catalogue_json_format() {
    let parsed = catalog::parse(MINIMAL).unwrap();
    let a = &parsed.assets[0];
    let defaults = serde_json::json!([a.rotations, a.cover, a.anchor_or_centre()]);
    assert_eq!(
        defaults,
        serde_json::json!([[0], "none", {"x": 0.5, "y": 0.5}])
    );
    // Every field of a placeholder record survives a round trip by name.
    let text = catalog::to_json(&lib().catalog).unwrap();
    assert_eq!(catalog::parse(&text).unwrap(), lib().catalog);
    let cases = [
        ("\"layer\"", "\"colour\":1,\"layer\"", "refused"),
        ("\"prop\",\"image\"", "\"ship\",\"image\"", "Unknown None"),
        ("\"layer\"", "\"cover\":\"full\",\"layer\"", "Prop Full"),
        ("\"layer\"", "\"cover\":\"total\",\"layer\"", "Prop Full"),
        ("\"prop\",\"image\"", "\"effect\",\"image\"", "Effect None"),
    ];
    for (from, to, want) in cases {
        let got = catalog::parse(&MINIMAL.replace(from, to)).map_or("refused".into(), |c| {
            format!("{:?} {:?}", c.assets[0].class, c.assets[0].cover)
        });
        assert_eq!(got, want, "{to}");
    }
    assert_eq!(
        serde_json::to_string(&catalog::Cover::Full).unwrap(),
        "\"total\""
    );
}
