//! Loading, stacking and querying libraries, and everything refused.

use crate::temp::Temp;
use crate::{draw, lib, library, opts, parts, placeholder_dir, refusal, scenes, wall};
use std::path::{Path, PathBuf};
use tektomancer_tactical::catalog::{self, AssetClass, WallRole};
use tektomancer_tactical::compose::canvas_size;
use tektomancer_tactical::layout::{AssetRef, EdgeAxis, TacticalLayout};
use tektomancer_tactical::library::{check_dir, family_base};
use tektomancer_tactical::library_stack::{read_stack_catalogs, stack_dirs};
use tektomancer_tactical::validate::{Rule, Thresholds};
use tektomancer_tactical::{render, render_region, render_region_tinted, Library, Rgba};

/// A one-barrel library directory whose image is at `image`.
fn barrel_dir(image: &str, bytes: &[u8]) -> Temp {
    let dir = Temp::new();
    let mut c = lib().catalog.clone();
    c.assets.retain(|a| a.id == "prop.barrel");
    c.assets[0].image = image.into();
    let json = catalog::to_json(&c).unwrap();
    std::fs::write(dir.join("catalog.json"), json).unwrap();
    std::fs::write(dir.join("b.png"), bytes).unwrap();
    dir
}

fn barrel_png() -> Vec<u8> {
    std::fs::read(placeholder_dir().join("props/prop.barrel.png")).unwrap()
}

#[test]
fn image_paths_may_not_leave_the_library() {
    let outside = Temp::new();
    let target = outside.join("b.png");
    std::fs::write(&target, barrel_png()).unwrap();
    for path in [
        "../b.png",
        target.to_str().unwrap(),
        "a/../../b.png",
        "./b.png",
    ] {
        let dir = barrel_dir(path, &barrel_png());
        let issues = check_dir(&dir, &Thresholds::default()).unwrap();
        let got: Vec<_> = issues
            .iter()
            .map(|i| (i.rule, i.message.contains("inside the library")))
            .collect();
        assert_eq!(got, [(Rule::ImageMissing, true)], "{path}");
    }
    let dir = barrel_dir("b.png", &barrel_png());
    assert_eq!(Library::load(&dir).unwrap().catalog.assets.len(), 1);
}

#[rustfmt::skip]
#[test]
fn damaged_images_and_catalogues_are_refused() {
    let png = barrel_png();
    let flipped = {
        let mut b = png.clone();
        let mid = b.len() / 2;
        b[mid] ^= 0xFF;
        b
    };
    for (what, bytes) in [
        ("empty", &[][..]),
        ("not a png", b"barrel"),
        ("cut header", &png[..20]),
        ("cut data", &png[..png.len() / 2]),
        ("flipped byte", &flipped),
    ] {
        let dir = barrel_dir("b.png", bytes);
        let message = refusal(Library::load(&dir));
        assert!(message.starts_with("Invalid: "), "{what}: {message}");
        assert!(message.contains("[image_missing]"), "{what}");
        let read = refusal(Rgba::read_png(&dir.join("b.png")));
        assert!(read.starts_with("Image: image "), "{what}: {read}");
    }
    let dir = Temp::new();
    assert!(refusal(Library::load(&dir)).starts_with("Io: "));
    std::fs::write(dir.join("catalog.json"), "{").unwrap();
    assert!(refusal(Library::load(&dir)).starts_with("Catalog: catalogue "));
}

/// Grey, grey with alpha, RGB, palette and 16-bit files all read as RGBA8.
#[test]
fn every_png_colour_type_reads_as_rgba() {
    use png::{BitDepth as D, ColorType as C};
    let dir = Temp::new();
    #[rustfmt::skip]
    let cases: [(C, D, &[u8], [u8; 4]); 6] = [
        (C::Grayscale, D::Eight, &[9], [9, 9, 9, 255]),
        (C::GrayscaleAlpha, D::Eight, &[9, 7], [9, 9, 9, 7]),
        (C::Rgb, D::Eight, &[1, 2, 3], [1, 2, 3, 255]),
        (C::Rgba, D::Eight, &[1, 2, 3, 4], [1, 2, 3, 4]),
        (C::Rgb, D::Sixteen, &[1, 0, 2, 0, 3, 0], [1, 2, 3, 255]),
        (C::Indexed, D::Eight, &[0], [5, 6, 7, 255]),
    ];
    for (colour, depth, data, want) in cases {
        let path = dir.join("p.png");
        let file = std::fs::File::create(&path).unwrap();
        let mut enc = png::Encoder::new(file, 1, 1);
        enc.set_color(colour);
        enc.set_depth(depth);
        if colour == C::Indexed {
            enc.set_palette(vec![5, 6, 7]);
        }
        let mut writer = enc.write_header().unwrap();
        writer.write_image_data(data).unwrap();
        writer.finish().unwrap();
        let img = Rgba::read_png(&path).unwrap();
        assert_eq!(img.get(0, 0), want, "{colour:?} {depth:?}");
    }
}

type Break = fn(&mut TacticalLayout);

fn edge(l: &mut TacticalLayout, x: u32, y: u32, kind: WallRole, kit: &str) {
    let axis = if y == 0 {
        EdgeAxis::Horizontal
    } else {
        EdgeAxis::Vertical
    };
    l.walls.push(wall(x, y, axis, kind, kit));
}

/// One placement of `asset` at `(1, 1)`, turned and mirrored.
fn placed(l: &mut TacticalLayout, asset: AssetRef, rotation: u16, mirror: bool) {
    crate::place(l, asset, 1.0, 1.0);
    (l.placements[0].rotation, l.placements[0].mirror) = (rotation, mirror);
}

fn id(id: &str) -> AssetRef {
    AssetRef::Id(id.into())
}

fn query(tag: &str) -> AssetRef {
    let tags = vec![tag.into()];
    AssetRef::Query { class: None, tags }
}

#[test]
fn inconsistent_layouts_are_refused() {
    #[rustfmt::skip]
    let cases: [(Break, &str); 12] = [
        (|l| l.width = 0, "empty map"),
        (|l| l.squares.truncate(3), "3 squares for a 4x3 map"),
        (|l| l.squares[0].ground = "lava".into(), "no texture for ground `lava`"),
        (|l| edge(l, 4, 0, WallRole::Run, "stone"), "wall segment (4, 0) is off the map"),
        (|l| edge(l, 0, 3, WallRole::Run, "stone"), "wall segment (0, 3) is off the map"),
        (|l| edge(l, 0, 1, WallRole::Tee, "stone"), "segment kind Tee is a joint"),
        (|l| edge(l, 0, 1, WallRole::Run, "glass"), "kit `glass` has no Run piece"),
        (|l| placed(l, id("prop.dragon"), 0, false), "Id(\"prop.dragon\") matches no asset"),
        (|l| placed(l, id("prop.cart"), 45, false), "prop.cart does not allow rotation 45"),
        (|l| placed(l, id("prop.crate"), 0, true), "may not be mirrored"),
        (|l| placed(l, query("function:inn"), 45, false), "does not allow rotation 45"),
        (|l| placed(l, query("no_such"), 0, false), "matches no asset"),
    ];
    let (mut c, images) = parts();
    let crates = c.assets.iter_mut().find(|a| a.id == "prop.crate");
    crates.unwrap().mirror = false;
    let unmirrored = library((c, images));
    for (broken, want) in cases {
        let mut l = TacticalLayout::new("bad", 4, 3, "grass");
        broken(&mut l);
        let result = render(&l, &unmirrored, 1, &opts(8, false));
        assert!(result.is_err(), "{want}");
        let message = refusal(result);
        assert!(message.starts_with("Layout: layout bad: "), "{message}");
        assert!(message.contains(want), "{want}: {message}");
    }
    let (mut c, images) = parts();
    c.assets
        .retain(|a| a.ground.as_deref() != Some("water_deep"));
    let dry = library((c, images));
    let mut wet = TacticalLayout::new("wet", 1, 1, "grass");
    wet.squares[0].water_depth_ft = 1;
    let message = refusal(wet.check(&dry));
    assert!(
        message.contains("water needs a `water_deep` texture"),
        "{message}"
    );
}

#[test]
fn renders_outside_the_limits_are_refused() {
    let l = TacticalLayout::new("small", 4, 4, "grass");
    for ppsq in [7, 1025] {
        let message = refusal(render(&l, lib(), 1, &opts(ppsq, false)));
        assert_eq!(
            message,
            format!("Options: render option: ppsq {ppsq} is outside 8–1024")
        );
    }
    for region in [
        [0, 0, 0, 1],
        [0, 0, 1, 0],
        [31, 0, 2, 1],
        [0, 31, 1, 2],
        [u32::MAX, 0, 2, 1],
    ] {
        let got = refusal(render_region(&l, lib(), 1, &opts(8, false), region));
        assert!(got.starts_with("Options: "), "{region:?}: {got}");
    }
    // 24 bytes a pixel under a 16 GiB ceiling: 26754 pixels a side.
    let side = |squares| canvas_size(&TacticalLayout::new("b", squares, squares, "grass"), 8);
    assert_eq!(side(3344).unwrap(), (26_752, 26_752));
    let mut wide = TacticalLayout::new("wide", 1, 1, "grass");
    wide.width = 5_000_000;
    for got in [
        refusal(side(3345)),
        refusal(canvas_size(&wide, 1024)),
        refusal(render(
            &TacticalLayout::new("big", 64, 64, "grass"),
            lib(),
            1,
            &opts(1024, true),
        )),
    ] {
        assert!(got.starts_with("ResourceLimit: "), "{got}");
    }
}

#[test]
fn tints_that_do_not_fit_are_refused() {
    let l = scenes::highlands();
    let good = scenes::tint(&l);
    use tektomancer_tactical::WorldTint as T;
    #[rustfmt::skip]
    let cases = [
        ("needs a step", T { step: 0, ..good.clone() }),
        ("needs a step", T { size: (1, 9), ..good.clone() }),
        ("needs a step", T { size: (9, 1), ..good.clone() }),
        ("colour count", T { ground: vec![], ..good.clone() }),
        ("colour count", T { water: vec![], ..good.clone() }),
        ("world lattice", T { origin: [-43, 508], ..good.clone() }),
        ("does not cover", T { origin: [-36, 508], ..good.clone() }),
        ("does not cover", T { origin: [-44, 516], ..good.clone() }),
        ("does not cover", T { origin: [-56, 508], ..good.clone() }),
    ];
    let go = |l: &TacticalLayout, t: &T| {
        let o = opts(8, false);
        refusal(render_region_tinted(l, lib(), 1, &o, [0, 0, 8, 8], t))
    };
    for (want, t) in cases {
        let got = go(&l, &t);
        assert!(got.contains(want), "{want}: {got}");
    }
    let mut local = l.clone();
    local.origin = None;
    assert!(go(&local, &good).contains("no world origin"));
}

#[test]
fn layout_json_format() {
    let mut l = scenes::house();
    l.squares[0].dryness = 3;
    l.origin = Some([128, -64]);
    let json = l.to_json().unwrap();
    assert_eq!(TacticalLayout::from_json(&json).unwrap(), l);
    assert_eq!(json.matches("\"dryness\"").count(), 1);
    let plain = TacticalLayout::new("t", 1, 1, "grass").to_json().unwrap();
    assert!(
        !plain.contains("origin") && !plain.contains("tags"),
        "{plain}"
    );
    let unknown = plain.replacen('{', "{\"colour\": 1,", 1);
    assert!(refusal(TacticalLayout::from_json(&unknown)).starts_with("LayoutJson: layout: "));
    let l = TacticalLayout::new("t", 2, 2, "dirt");
    assert_eq!(l.square(-5, 9).ground, "dirt");
}

#[rustfmt::skip]
#[test]
fn queries_match_bare_and_namespaced_tags() {
    let has = |tags: &[&str], id: &str| {
        let tags: Vec<_> = tags.iter().map(|t| (*t).to_string()).collect();
        lib()
            .query(Some(AssetClass::Prop), &tags)
            .iter()
            .any(|a| a.id == id)
    };
    for (tags, id, want) in [
        (&["function:inn"][..], "prop.barrel", true),
        (&["inn"], "prop.barrel", true),
        (&["biome:inn"], "prop.barrel", false),
        (&["function:inn"], "prop.anvil", false),
        (&["culture:human"], "prop.barrel", true),
        (&["wealth:inn"], "prop.barrel", false),
        (&["free:light"], "prop.candle_stand", true),
        (&["craft:weaver"], "prop.loom", true),
        (
            &["function:temple", "free:light"],
            "prop.candle_stand",
            true,
        ),
        (&["function:temple", "free:light"], "prop.pew", false),
    ] {
        assert_eq!(has(tags, id), want, "{tags:?} {id}");
    }
    for (id, base) in [
        ("prop.barrel.alt3", "prop.barrel"),
        ("wall.stone.run.alt12", "wall.stone.run"),
        ("prop.altar", "prop.altar"),
        ("prop.barrel.alt", "prop.barrel.alt"),
        ("prop.x.altx", "prop.x.altx"),
        (".alt1", ".alt1"),
    ] {
        assert_eq!(family_base(id), base);
    }
}

#[rustfmt::skip]
#[test]
fn stack_specs_split_on_colons_except_drive_letters() {
    let dirs = |spec: &str| -> Vec<PathBuf> { stack_dirs(Path::new(spec)) };
    for (spec, want) in [
        (r"D:\a\lib:D:\a\base", &[r"D:\a\lib", r"D:\a\base"][..]),
        ("c:/art:assets/base", &["c:/art", "assets/base"]),
        (r"rel\lib:Z:\base", &[r"rel\lib", r"Z:\base"]),
        (
            r"\\?\C:\top:\\.\D:\bottom",
            &[r"\\?\C:\top", r"\\.\D:\bottom"],
        ),
        ("a:b:/abs", &["a", "b:/abs"]),
        ("x:y", &["x", "y"]),
        ("a::/b:", &["a", "/b"]),
    ] {
        let want: Vec<PathBuf> = want.iter().map(PathBuf::from).collect();
        assert_eq!(dirs(spec), want, "{spec}");
    }
    assert!(refusal(Library::load_stack(Path::new(":"))).contains("empty library stack"));
    assert!(refusal(Library::layered(&[])).contains("no library layers"));
}

/// The placeholder's assets named by `ids`, as a library called `top`.
fn top(ids: &[&str]) -> Library {
    let (mut c, images) = parts();
    c.library = "imported".into();
    c.library_version = "1".into();
    c.assets.retain(|a| ids.contains(&a.id.as_str()));
    for a in &mut c.assets {
        a.provenance = "test import".into();
    }
    let images = (c.assets.iter())
        .map(|a| (a.id.clone(), images[&a.id].clone()))
        .collect();
    library((c, images))
}

#[test]
fn an_upper_layer_replaces_whole_slots() {
    let upper = top(&["prop.barrel", "ground.grass.1", "effect.frost.0"]);
    let merged = Library::layered(&[upper, lib().clone()]).unwrap();
    assert_eq!(merged.catalog.library, "imported:placeholder");
    let mine: Vec<_> = (merged.catalog.assets.iter())
        .filter(|a| a.provenance == "test import")
        .map(|a| a.id.as_str())
        .collect();
    assert_eq!(mine, ["ground.grass.1", "prop.barrel", "effect.frost.0"]);
    // The other grass and frost variants are shadowed; all else falls back.
    let shadowed = lib().textures("grass").len() - 1 + 2;
    assert_eq!(
        merged.catalog.assets.len(),
        lib().catalog.assets.len() - shadowed
    );
    // A layer of takes only replaces the plain asset.
    let (mut c, mut images) = parts();
    c.assets.retain(|a| a.id == "prop.barrel");
    c.assets[0].id = "prop.barrel.alt1".into();
    let img = images.remove("prop.barrel").unwrap();
    let takes = library((c, [("prop.barrel.alt1".to_string(), img)].into()));
    let merged = Library::layered(&[takes, lib().clone()]).unwrap();
    let family: Vec<_> = (merged.family("prop.barrel").iter())
        .map(|a| a.id.as_str())
        .collect();
    assert_eq!(family, ["prop.barrel.alt1"]);
}

#[test]
fn a_stack_loads_from_directories_and_rescales() {
    let mut spec = placeholder_dir().into_os_string();
    let dir = barrel_dir("b.png", &barrel_png());
    let mut both = dir.as_os_str().to_owned();
    both.push(":");
    both.push(&spec);
    let stack = Library::load_stack(Path::new(&both)).unwrap();
    assert_eq!(stack.catalog.library, "placeholder:placeholder");
    assert_eq!(stack.catalog.assets.len(), lib().catalog.assets.len());
    assert_eq!(read_stack_catalogs(Path::new(&both)).unwrap().len(), 2);
    spec.push(":");
    let junk = barrel_dir("b.png", b"junk");
    spec.push(&*junk);
    let message = refusal(Library::load_stack(Path::new(&spec)));
    assert!(message.contains("library stack layer"), "{message}");
    assert!(message.contains("[image_missing]"), "{message}");
    // A half-size top layer: lower layers shrink to it.
    let at = |ppsq: u32| {
        let (mut c, images) = parts();
        c.assets.retain(|a| a.id == "prop.crate");
        c.pixels_per_square = ppsq;
        // A hard-edged block: resized placeholders can fail `alpha_fringe`.
        let mut img = Rgba::new(ppsq, ppsq);
        for y in 8..ppsq - 8 {
            for x in 8..ppsq - 8 {
                img.set(x, y, images["prop.crate"].get(0, 0).map(|_| 255));
            }
        }
        library((c, [("prop.crate".to_string(), img)].into()))
    };
    let merged = Library::layered(&[at(64), top(&["prop.table"])]).unwrap();
    let table = merged.image("prop.table").unwrap();
    assert_eq!((table.width, table.height), (128, 64));
    // At 1024 px a square the 4 x 4 placeholders would be 4096 px a side.
    let message = refusal(Library::layered(&[at(1024), lib().clone()]));
    assert!(message.contains("2048 px rescale limit"), "{message}");
}

/// Sets are cached by size and texture content.
#[test]
fn a_texture_set_is_cached_per_size() {
    let fresh = library(parts());
    let a = fresh.texture_set(16);
    assert!(std::sync::Arc::ptr_eq(&a, &fresh.texture_set(16)));
    assert!(!std::sync::Arc::ptr_eq(&a, &fresh.texture_set(8)));
    for ppsq in 9..20 {
        let _ = fresh.texture_set(ppsq);
    }
    let l = TacticalLayout::new("t", 4, 4, "grass");
    assert!(draw(&l, &fresh, opts(16, false)) == draw(&l, &library(parts()), opts(16, false)));
    // A changed texture list is not served the old set.
    let mut changed = library(parts());
    let _ = changed.texture_set(16);
    changed.catalog.assets.retain(|a| a.id != "ground.grass.1");
    assert!(draw(&l, &changed, opts(16, false)) != draw(&l, &fresh, opts(16, false)));
}

#[test]
fn substitutes_are_tried_nearest_first() {
    use tektomancer_tactical::substitute::nearest;
    let chain = |key: &str| -> &'static [&'static str] {
        match key {
            "a" => &["b", "c"],
            "b" => &["a", "d"],
            _ => &[],
        }
    };
    for (has, want) in [
        ("c d", Some("c")),
        ("d", Some("d")),
        ("a", None),
        ("", None),
    ] {
        assert_eq!(nearest("a", chain, |k| has.contains(k)), want, "{has}");
    }
}
