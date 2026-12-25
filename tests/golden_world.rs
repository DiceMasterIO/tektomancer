//! The determinism gate: the MICRO world of seed 42, by the legacy generator
//! and by every fine recipe, is the bytes pinned in `tests/golden/` on every
//! platform. New behaviour goes behind a new recipe (logic/02 §fine-formation
//! recipes).
//!
//! `TEKTOMANCER_BLESS=1` rewrites the files; read the diff. Recipe 5 is the output of
//! v0.1 and must never be blessed again.
#![allow(clippy::unwrap_used)]

// In one program, so that the worlds are generated side by side.
mod arid_recipe7;
mod e2e_village;
#[path = "support/gate.rs"]
mod gate;
#[path = "support/golden.rs"]
mod golden;
#[path = "support/society.rs"]
mod society;
#[path = "support/temp.rs"]
mod temp;

use society::world;
use std::fs;
use std::path::Path;
use tektomancer::{
    FineDeliveryLimits, GenerateConfig, ImageQuality, MapStyle, OverviewLook, World,
};
use temp::Temp;

const MICRO: GenerateConfig = GenerateConfig::MICRO;

fn digest(name: &str, bytes: &[u8]) -> String {
    format!("{name}  {}", blake3::hash(bytes).to_hex())
}

/// `<path>  <digest>` of every file of a world.
fn digests(dir: &Path) -> Vec<String> {
    let line = |file: &Path| {
        let name = file.strip_prefix(dir).unwrap().to_str().unwrap();
        digest(&name.replace('\\', "/"), &fs::read(file).unwrap())
    };
    let files = world::files(dir);
    files.iter().map(|file| line(file)).collect()
}

fn check(name: &str, lines: &[String]) {
    let path = world::workspace().join(format!("tests/golden/{name}.txt"));
    let found = lines.join("\n");
    if std::env::var_os("TEKTOMANCER_BLESS").is_some() {
        fs::write(&path, &found).unwrap();
    }
    let pinned = fs::read_to_string(&path).unwrap();
    assert_eq!(found.trim(), pinned.trim(), "{name} changed");
}

#[test]
fn the_legacy_world_is_pinned() {
    let dir = Temp::new();
    let at = dir.join("world");
    tektomancer::generate(42, MICRO, &at).unwrap();
    check("micro-42", &digests(&at));
}

/// Checks every file of the world a recipe makes, and its Atlas overview.
fn check_recipe(version: u16) {
    let dir = Temp::new();
    let (at, limits) = (dir.join("world"), FineDeliveryLimits::default());
    let manifest = tektomancer::generate_from_fine_recipe(42, MICRO, &at, limits, version).unwrap();
    let fine = manifest.fine_terrain.unwrap();
    assert_eq!((fine.recipe_version, fine.attempt), (version, 0));
    let mut lines = digests(&at);
    // The manifest names the build.
    lines.retain(|line| !line.starts_with("world.json"));
    let world = World::load(&at).unwrap();
    let overview = |px, style, oblique| {
        let (size, look) = (ImageQuality::new(px).unwrap(), OverviewLook { oblique });
        tektomancer::export_overview_with_look(&world, &dir, size, style, look)
    };
    let read = |png| fs::read(png).unwrap();
    let atlas = read(overview(4_096, MapStyle::Atlas, false).unwrap());
    lines.push(digest("atlas-overview-4k.png", &atlas));
    check(&format!("micro-42-recipe{version}"), &lines);
    if version == 6 {
        let oblique = read(overview(1_024, MapStyle::Atlas, true).unwrap());
        golden::check("oblique", [("recipe 6".into(), oblique)]);
        overview(1_024, MapStyle::Classic, true).unwrap_err();
    }
}

#[test]
fn recipe_5_replays_v0_1() {
    check_recipe(5);
}

#[test]
fn recipe_6_replays_v0_2() {
    check_recipe(6);
}

#[test]
fn recipe_7_is_pinned() {
    check_recipe(7);
}

#[test]
fn recipe_8_is_pinned() {
    check_recipe(8);
}

#[test]
fn recipe_9_is_pinned() {
    check_recipe(9);
}

#[test]
fn unknown_recipes_write_nothing() {
    let dir = Temp::new();
    for version in [0, 1, 3, 10] {
        let (at, limits) = (dir.join("world"), FineDeliveryLimits::default());
        let refused = tektomancer::generate_from_fine_recipe(42, MICRO, &at, limits, version);
        assert!(refused.unwrap_err().to_string().contains("recipe"));
        assert!(!at.exists(), "recipe {version}");
    }
}
