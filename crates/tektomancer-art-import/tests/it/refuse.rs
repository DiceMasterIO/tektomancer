//! Names, manifests and inputs the importer refuses or explains.

use crate::temp::Temp;
use crate::{fixtures, placeholder};
use tektomancer_art_import::manifest::{parse_hex, Manifest};
use tektomancer_art_import::naming::parse;
use tektomancer_art_import::{import, vocab, ImportError, ImportOptions};

#[rustfmt::skip]
#[test]
fn file_names_follow_the_convention() {
    for (stem, id) in [
        ("prop.anvil__comfy_00012_", "prop.anvil"),
        ("veg.tree_oak.v3", "veg.tree_oak"),
        ("effect.frost.take2", "effect.frost"),
        ("ground.grass.whatever", "ground.grass"),
        ("ground.water_deep", "water.water_deep"),
        ("water.water_shallow.2", "water.water_shallow"),
        ("wall.stone.corner__take2", "wall.stone.corner"),
    ] {
        assert_eq!(parse(stem).unwrap().base_id(), id, "{stem}");
    }
    for (stem, why) in [
        ("wall.stone.cornr", "expected a role"),
        ("wall.stone", "expected a role"),
        ("wall", "expected a kit name"),
        ("ComfyUI_00001_", "map them in the manifest"),
        ("prop.", "expected a prop name"),
        ("prop.Anvil", "expected a prop name"),
        ("veg", "expected a vegetation name"),
        ("effect", "expected an effect name"),
        ("ground", "expected a ground key"),
    ] {
        let message = parse(stem).unwrap_err();
        assert!(message.contains(why), "{stem}: {message}");
    }
    let near = |word, known| vocab::suggest(word, known);
    assert_eq!(near("anvill", vocab::PROPS), Some("anvil"));
    assert_eq!(near("tree_ok", vocab::VEGETATION), Some("tree_oak"));
    assert_eq!(near("spaceship_hangar", vocab::PROPS), None);
}

#[rustfmt::skip]
#[test]
fn bad_manifests_are_refused() {
    let dir = Temp::new();
    let path = dir.join("import.toml");
    for (text, why) in [
        ("[library]\nnmae = 1", "unknown field"),
        ("[[asset]]\nholes = \"fill\"", "unknown variant"),
        (
            "[[asset]]\nid = \"prop.table\"\nfootprint = [17, 1]",
            "prop.table: footprint 17x1",
        ),
        (
            "[[asset]]\nfile = \"a.png\"\nfootprint = [1, 4000]",
            "a.png: footprint",
        ),
        ("[[asset]]\nfootprint = [0, 2]", "asset ?: footprint"),
    ] {
        std::fs::write(&path, text).unwrap();
        let error = Manifest::read(&path).unwrap_err();
        assert!(matches!(error, ImportError::Manifest { .. }), "{error}");
        assert!(error.to_string().contains(why), "{error}");
    }
    std::fs::write(
        &path,
        "[[asset]]\nid = \"prop.table\"\nfootprint = [16, 16]",
    )
    .unwrap();
    assert!(Manifest::read(&path).is_ok());
    assert_eq!(
        ["#6b7d45", "6B7D45", "#6b7d4", "#6b7d4g"].map(parse_hex),
        [
            Some([0x6b, 0x7d, 0x45]),
            Some([0x6b, 0x7d, 0x45]),
            None,
            None
        ]
    );
}

#[test]
fn unusable_inputs_stop_the_import() {
    let dir = Temp::new();
    let raw = dir.join("raw");
    fixtures::write_png(&fixtures::crate_on_grey(), &raw.join("prop.crate.png"), &[]);
    let run = |manifest: &str, raw_dir: &str, base: &str| {
        std::fs::write(dir.join("import.toml"), manifest).unwrap();
        let options = ImportOptions {
            raw_dir: dir.join(raw_dir),
            out_dir: dir.join("lib"),
            manifest: Some(dir.join("import.toml")),
            base: (!base.is_empty()).then(|| dir.join(base)),
            ..ImportOptions::default()
        };
        let error = import(&options).err()?;
        let debug = format!("{error:?}");
        Some(
            debug
                .chars()
                .take_while(|c| c.is_alphanumeric())
                .collect::<String>(),
        )
    };
    let kind = |k: &str| Some(k.to_string());
    assert_eq!(run("", "raw", ""), None);
    assert_eq!(run("", "nowhere", ""), kind("Io"));
    assert_eq!(run("", "raw", "nowhere"), kind("Tactical"));
    assert_eq!(
        run("[library]\npixels_per_square = 0", "raw", ""),
        kind("Options")
    );
    assert_eq!(
        run("[grade]\npalette = [\"red\"]", "raw", ""),
        kind("Options")
    );
    assert_eq!(
        run("[grade]\nreference = \"nowhere.png\"", "raw", ""),
        kind("Tactical")
    );
    assert_eq!(run("x", "raw", ""), kind("Manifest"));
    let missing = ImportOptions {
        manifest: Some(dir.join("nowhere.toml")),
        ..ImportOptions::default()
    };
    assert!(matches!(import(&missing), Err(ImportError::Io { .. })));
    // A reference named relative to the manifest is found beside it.
    fixtures::write_png(&fixtures::grass_raw(1), &dir.join("ref.png"), &[]);
    assert_eq!(run("[grade]\nreference = \"ref.png\"", "raw", ""), None);
    let base = placeholder();
    assert_eq!(run("", "raw", base.to_str().unwrap()), None);
}
