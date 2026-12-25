//! Background removal on single images, and the defaults per asset name.

use crate::{fixtures, golden};
use tektomancer_art_import::fit::{fit_canvas, fit_cutout, fit_fill, fit_vegetation};
use tektomancer_art_import::holes::HolePolicy;
use tektomancer_art_import::image_io::{parse_meta, GenMeta, RawImage};
use tektomancer_art_import::manifest::{HoleMode, ShadowMode};
use tektomancer_art_import::matte::{cut_out, Cutout};
use tektomancer_art_import::meta::class_default;
use tektomancer_art_import::naming::Target;
use tektomancer_art_import::ops::distance_to;
use tektomancer_art_import::pipeline::process;
use tektomancer_art_import::shadow::direction;
use tektomancer_art_import::structured::register;
use tektomancer_art_import::vocab;
use tektomancer_art_import::wall::{arms, check, Orientation};
use tektomancer_tactical::catalog::{Footprint, WallRole};
use tektomancer_tactical::{Library, Rgba};

fn case(name: String, img: &Rgba, fixes: &[String], flags: &[String]) -> (String, Vec<u8>) {
    let mut bytes = img.data.clone();
    bytes.extend(format!("{fixes:?}{flags:?}").into_bytes());
    (name, bytes)
}

/// Shadows cast in eight directions, hard and soft, stripped or kept.
#[rustfmt::skip]
#[test]
fn baked_shadows() {
    let mut cases = Vec::new();
    for offset in [
        (14, 0),
        (12, 12),
        (0, 14),
        (-12, 12),
        (-14, 0),
        (-12, -12),
        (0, -14),
        (12, -12),
        (0, 0),
    ] {
        for (soft, mode) in [
            (1.0, ShadowMode::Strip),
            (25.0, ShadowMode::Strip),
            (1.0, ShadowMode::Keep),
        ] {
            let raw = fixtures::stone_with_shadow(offset, soft);
            let Cutout { img, fixes, flags } = cut_out(&raw, mode, HolePolicy::Strict);
            cases.push(case(
                format!("{offset:?} {soft} {mode:?}"),
                &img,
                &fixes,
                &flags,
            ));
        }
    }
    golden::check("shadows", cases);
}

/// Enclosed pockets: leaf gaps go, a white sheet stays unless asked, and
/// real alpha is left alone.
#[test]
fn enclosed_pockets() {
    let canopy = fixtures::canopy_on_white();
    let sheet = fixtures::sheet_on_white();
    let alpha = |img: &Rgba, policy, x, y| cut_out(img, ShadowMode::Strip, policy).img.get(x, y)[3];
    assert_eq!(alpha(&canopy, HolePolicy::Off, 100, 95), 255, "the defect");
    assert_eq!(alpha(&canopy, HolePolicy::Foliage, 100, 95), 0);
    assert_eq!(alpha(&canopy, HolePolicy::Foliage, 140, 80), 0, "crack");
    assert_eq!(alpha(&canopy, HolePolicy::Foliage, 170, 120), 255, "leaves");
    assert_eq!(alpha(&sheet, HolePolicy::Foliage, 120, 120), 255);
    assert_eq!(alpha(&sheet, HolePolicy::Forced, 120, 120), 0);

    let veg = || Target::Vegetation {
        name: "tree_oak".into(),
    };
    let prop = || Target::Prop {
        name: "wreath".into(),
    };
    let policies = [
        HolePolicy::for_asset(&veg(), None),
        HolePolicy::for_asset(&prop(), None),
        HolePolicy::for_asset(&veg(), Some(HoleMode::Keep)),
        HolePolicy::for_asset(&prop(), Some(HoleMode::Clear)),
    ];
    use HolePolicy::{Foliage, Forced, Off, Strict};
    assert_eq!(policies, [Foliage, Strict, Off, Forced]);

    let mut cut = canopy.clone();
    for y in 0..240 {
        for x in 0..240 {
            if (x as i32 - 120).pow(2) + (y as i32 - 120).pow(2) > 6400 {
                cut.set(x, y, [0; 4]);
            }
        }
    }
    let raw = RawImage {
        rgba: cut,
        has_alpha: true,
        meta: GenMeta::default(),
    };
    let run = |holes| {
        let options = (64, ShadowMode::Strip, holes, None);
        let asset = class_default(&veg());
        process(&raw, asset, veg(), "raw.png".into(), options).img
    };
    assert!(run(None) == run(Some(HoleMode::Keep)));
    assert!(run(Some(HoleMode::Clear)) == run(Some(HoleMode::Keep)));
}

/// The record every vocabulary name gets when no base library has it.
#[test]
fn class_defaults() {
    let named = |names: &[&str], make: fn(String) -> Target| {
        let all = names.iter().map(|n| make((*n).to_string()));
        all.map(|t| class_default(&t)).collect::<Vec<_>>()
    };
    let walls: Vec<_> = vocab::WALL_KITS
        .iter()
        .flat_map(|kit| WallRole::ALL.map(|role| ((*kit).to_string(), role)))
        .map(|(kit, role)| class_default(&Target::Wall { kit, role }))
        .collect();
    #[rustfmt::skip]
    let groups = [
        (
            "ground",
            named(vocab::GROUND_KEYS, |key| Target::Texture { key }),
        ),
        ("prop", named(vocab::PROPS, |name| Target::Prop { name })),
        (
            "veg",
            named(vocab::VEGETATION, |name| Target::Vegetation { name }),
        ),
        (
            "effect",
            named(vocab::EFFECT_TEXTURES, |name| Target::Effect { name }),
        ),
        (
            "decal",
            named(vocab::EFFECT_DECALS, |name| Target::Effect { name }),
        ),
        ("wall", walls),
    ];
    let cases =
        groups.map(|(name, assets)| (name.to_string(), serde_json::to_vec(&assets).unwrap()));
    golden::check("class_defaults", cases);
}

#[test]
fn generator_metadata_is_recovered() {
    let meta = |key: &str, text: &str| {
        let m = parse_meta(&[(key.into(), text.into())]);
        (m.prompt, m.seed, m.model)
    };
    let found = |p: &str, seed, model: &str| (Some(p.into()), Some(seed), Some(model.into()));
    let graph = r#"{
        "3": {"class_type": "KSampler", "inputs": {"noise_seed": 812734}},
        "4": {"class_type": "CheckpointLoaderSimple", "inputs": {"ckpt_name": "flux1"}},
        "6": {"class_type": "CLIPTextEncodeFlux", "inputs": {"t5xxl": "top-down iron anvil"}},
        "7": {"class_type": "CLIPTextEncode", "inputs": {"text": "shadow"}}
    }"#;
    assert_eq!(
        meta("prompt", graph),
        found("top-down iron anvil", 812_734, "flux1")
    );
    let a1111 = "a barrel\nNegative prompt: shadow\nSteps: 20, Seed: 42, Model: sdxl";
    assert_eq!(meta("parameters", a1111), found("a barrel", 42, "sdxl"));
    for junk in ["{", "[1]"] {
        assert_eq!(meta("prompt", junk), (None, None, None), "{junk}");
    }
}

/// Fits and registrations no import of the raw set reaches.
#[rustfmt::skip]
#[test]
fn fits_and_registrations() {
    let fp = |w, h| Footprint { w, h };
    let tall = fixtures::wall_piece("s");
    let log = cut_out(&tall, ShadowMode::Strip, HolePolicy::Off).img;
    let empty = Rgba::new(40, 60);
    let wide = fixtures::grass_raw(3);
    let fits = [
        ("turned", fit_cutout(&log, fp(2, 1), 32, true)),
        ("unturned", fit_cutout(&log, fp(2, 1), 32, false)),
        ("shrunk", fit_vegetation(&fixtures::crate_on_grey(), fp(1, 1), 32)),
        ("cropped", fit_canvas(&wide, 32)),
        ("no cutout", fit_cutout(&empty, fp(1, 1), 32, true)),
        ("no plant", fit_vegetation(&empty, fp(1, 1), 32)),
        ("no floor", fit_fill(&empty, fp(1, 1), 32)),
    ];
    let mut cases: Vec<_> = fits.iter().map(|(name, f)| case((*name).into(), &f.img, &f.fixes, &f.flags)).collect();
    let bricks = fixtures::cobbles_raw((0, 0), 0);
    for (name, other) in [("shifted", fixtures::cobbles_raw((41, 23), 18)), ("flat", Rgba::filled(600, 600, [9; 4])), ("size", empty)] {
        let (img, found) = register(&bricks, &other);
        cases.push(case(name.into(), &img, &[format!("{found:?}")], &[]));
    }
    let Cutout { img, fixes, flags } = cut_out(&wide, ShadowMode::Strip, HolePolicy::Off);
    cases.push(case("no backdrop".into(), &img, &fixes, &flags));
    golden::check("fits", cases);
}

/// A diagonal needs each part over 0.35 of the other; y grows south.
#[rustfmt::skip]
#[test]
fn shadow_directions() {
    for (offset, want) in [
        ((1.0, 0.0), "E"), ((1.0, 1.0), "SE"), ((0.0, 1.0), "S"), ((-1.0, 1.0), "SW"),
        ((-1.0, 0.0), "W"), ((-1.0, -1.0), "NW"), ((0.0, -1.0), "N"), ((1.0, -1.0), "NE"),
        ((0.35, 1.0), "S"), ((-0.35, 1.0), "S"), ((1.0, 0.35), "E"), ((1.0, -0.35), "E"),
        ((0.0, 0.0), "centre"),
    ] {
        assert_eq!(direction(offset), want, "{offset:?}");
    }
}

#[test]
fn mask_distance_counts_diagonals_as_one() {
    let from = |at| {
        let mut mask = [false; 9];
        mask[at] = true;
        distance_to(&mask, 3, 3)
    };
    assert_eq!(from(0), [0, 1, 2, 1, 1, 2, 2, 2, 2]);
    assert_eq!(from(8), [2, 2, 2, 2, 1, 1, 2, 1, 0]);
}

#[test]
fn every_placeholder_wall_piece_is_canonical() {
    let lib = Library::load(&crate::placeholder()).unwrap();
    for a in &lib.catalog.assets {
        let Some(piece) = &a.wall else { continue };
        let (img, role) = (lib.image(&a.id).unwrap(), piece.role);
        assert_eq!(check(img, role), Orientation::Canonical, "{}", a.id);
        if role != WallRole::Cross && (role.is_edge() || arms(img).is_some()) {
            let turned = img.rotated(1);
            let Orientation::Turn(k) = check(&turned, role) else {
                panic!("{} turned is not detected", a.id);
            };
            assert_eq!(check(&turned.rotated(k), role), Orientation::Canonical);
        }
    }
}
