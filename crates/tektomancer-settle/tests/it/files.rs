//! Writing `society/`, the generation stamp and refusing damaged files.

use crate::temp::Temp;
use crate::{overlay_input, unstamped, world, SYN};
use std::path::Path;
use tektomancer_settle::error::SettleError;
use tektomancer_settle::output::{self, SettlementsFile};
use tektomancer_settle::render::band::SocietyBandOverlay;
use tektomancer_settle::render::guard::scratch_dir;
use tektomancer_settle::stamp::{Provenance, DETACHED};
use tektomancer_settle::{encode_stamped, load, SOCIETY_DIR};

#[test]
fn write_stores_the_encoded_files_and_no_other() {
    let dir = Temp::new();
    let society = dir.join("society");
    tektomancer_settle::write(&society, &SYN.grid, 42, &SYN.society).unwrap();
    let mut want: Vec<_> = SYN
        .files
        .iter()
        .map(|(n, b)| (society.join(n), b.clone()))
        .collect();
    want.sort();
    let got: Vec<_> = world::files(&society)
        .into_iter()
        .map(|p| (p.clone(), std::fs::read(p).unwrap()))
        .collect();
    assert_eq!(got, want);
    let (_, _, roads) = output::read_road_map(&society.join("roads.bin")).unwrap();
    assert_eq!(roads, SYN.society.network.raster);
}

#[test]
fn stamp_names_the_world_and_follows_every_output() {
    let prov = Provenance {
        seed: 42,
        world_arda_version: "0.8.1".into(),
        recipe_version: Some(7),
        world_json: "00".repeat(16),
    };
    let stamp = |files: &[(&str, Vec<u8>)]| {
        let file: SettlementsFile = serde_json::from_slice(&files[0].1).unwrap();
        file.stamp.unwrap()
    };
    let encode = |prov: &Provenance, s: &tektomancer_settle::Society| {
        stamp(&encode_stamped(Path::new("s"), &SYN.grid, s, prov).unwrap())
    };
    let first = encode(&prov, &SYN.society);
    assert_eq!(
        (
            &*first.seed,
            first.recipe_version,
            &first.world_json,
            first.id.len()
        ),
        ("42", Some(7), &prov.world_json, 32)
    );
    let other = Provenance {
        world_json: "11".repeat(16),
        ..prov.clone()
    };
    assert_ne!(encode(&other, &SYN.society).id, first.id);
    let mut moved = SYN.society.clone();
    moved.settlements[0].population += 1;
    assert_ne!(encode(&prov, &moved).id, first.id);
    assert_eq!(stamp(&SYN.files).world_json, DETACHED);
    assert_eq!(unstamped("roads.json", b"as is"), b"as is");
}

/// Magic, version 1, width, height, then whatever follows.
fn header(magic: &[u8; 8], version: u32, w: u32, h: u32, rest: &[u8]) -> Vec<u8> {
    let words = [version, w, h].map(u32::to_le_bytes).concat();
    [magic.as_slice(), &words, rest].concat()
}

#[test]
fn damaged_rasters_are_refused_from_their_headers() {
    let dir = Temp::new();
    let path = dir.join("landuse.bin");
    let ok = output::LANDUSE_MAGIC;
    let short = zstd::bulk::compress(&[0; 9], 1).unwrap();
    let long = zstd::bulk::compress(&[0; 11], 1).unwrap();
    for (case, bytes) in [
        ("truncated", ok.to_vec()),
        ("foreign", header(output::ROADS_MAGIC, 1, 1, 1, &[])),
        ("version", header(ok, 2, 1, 1, &[])),
        ("empty", header(ok, 1, 0, 5, &[])),
        // 21 GB claimed by a tiny file: refused before any allocation.
        ("bomb", header(ok, 1, 65_535, 65_535, &[0])),
        ("short payload", header(ok, 1, 2, 1, &short)),
        ("long payload", header(ok, 1, 2, 1, &long)),
    ] {
        std::fs::write(&path, bytes).unwrap();
        let err = output::read_landuse(&path).unwrap_err();
        assert!(matches!(err, SettleError::Format { .. }), "{case}: {err}");
    }
}

#[test]
fn stale_or_missing_society_files_are_errors() {
    let dir = Temp::new();
    assert!(matches!(
        tektomancer_settle::render::Society::read(&dir),
        Err(SettleError::Io { .. })
    ));
    let society = dir.join(SOCIETY_DIR);
    tektomancer_settle::write(&society, &SYN.grid, 42, &SYN.society).unwrap();
    let map = [1_u16; 4];
    output::write_realm_map(&society.join("realms.bin"), 2, 2, &map).unwrap();
    assert!(matches!(
        tektomancer_settle::render::Society::read(&dir),
        Err(SettleError::Format { .. })
    ));
}

#[test]
fn overlay_refuses_mismatched_or_off_world_input() {
    type Damage = fn(&mut tektomancer_settle::render::Society);
    let cases: [(&str, Damage); 4] = [
        ("small realm map", |s| s.realm_map.truncate(4)),
        ("no width", |s| s.size.0 = 0),
        ("far road", |s| {
            s.roads.roads[0].segments[0][0] = [1_000_000_000_000_000, 0];
        }),
        ("far settlement", |s| s.settlements.settlements[0].x_m = -1),
    ];
    for (case, damage) in cases {
        let mut soc = overlay_input();
        damage(&mut soc);
        let got = SocietyBandOverlay::new(soc, 320, 240);
        assert!(matches!(got, Err(SettleError::Format { .. })), "{case}");
    }
}

#[test]
fn scratch_directories_never_reuse_a_planted_path() {
    let base = Temp::new();
    let planted = base.join(format!(
        "tektomancer-settle-render-{}-0",
        std::process::id()
    ));
    std::fs::create_dir(&planted).unwrap();
    assert_ne!(scratch_dir(&base).unwrap(), planted);
}

#[test]
fn a_world_over_budget_is_refused() {
    let w = tektomancer::World::load(world::plain()).unwrap();
    let err = load::load_grid(&w, 1000).unwrap_err();
    assert!(matches!(err, SettleError::Budget { budget: 1000, .. }));
}
