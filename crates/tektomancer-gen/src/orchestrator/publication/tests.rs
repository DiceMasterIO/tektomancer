use super::*;
use crate::orchestrator::tests::fixtures::{refusal, world};
use crate::temp::Temp;
use tektomancer_core::{read_manifest, ValidationStats, FORMAT_VERSION};

fn manifest() -> Manifest {
    Manifest {
        format_version: FORMAT_VERSION,
        arda_version: "test".to_owned(),
        seed: 42,
        config: world(64, 64),
        areas_wide: 1,
        areas_high: 1,
        stats: ValidationStats {
            land_fraction_permille: 500,
            area_count: 1,
            settlement_count: 0,
            named_river_count: 0,
            river_count: 1,
        },
        fine_terrain: None,
    }
}

#[test]
fn a_world_loads_only_once_committed() {
    let dir = Temp::new();
    let output = WorldOutput::begin(&dir).unwrap();
    fs::create_dir(output.scratch().join("nested")).unwrap();
    fs::write(output.scratch().join("nested/flow.bin"), "private").unwrap();
    output.write_layer(Path::new("a/b"), b"layer").unwrap();
    let early = read_manifest(&dir);
    assert!(matches!(early, Err(LoadError::ManifestMissing { .. })));
    output.commit(&manifest()).unwrap();
    assert_eq!(read_manifest(&dir).unwrap(), manifest());
    assert_eq!(fs::read(dir.join("a/b")).unwrap(), b"layer");
    assert_eq!(fs::read_dir(&*dir).unwrap().count(), 2);
}

/// A layer is written once, inside the world and under no name of its own,
/// and an interrupted world needs a clean rerun.
#[test]
fn nothing_is_overwritten() {
    let dir = Temp::new();
    let output = WorldOutput::begin(&dir).unwrap();
    output.write_layer(Path::new("a/b"), b"once").unwrap();
    let write = |name: &str| refusal(output.write_layer(Path::new(name), b"twice"));
    for name in ["a/b", "a/b/c"] {
        assert!(write(name).starts_with("world output I/O on"));
    }
    for name in ["", "/absolute", "../escape", "a/../../escape"] {
        assert_eq!(write(name), "invalid generated layer path", "{name}");
    }
    for name in [MANIFEST_NAME, MARKER, SCRATCH, PENDING] {
        assert_eq!(write(&format!("{name}/x")), "invalid generated layer path");
    }
    drop(output);
    assert!(refusal(WorldOutput::begin(&dir)).contains("not empty"));
    assert!(refusal(WorldOutput::begin(&dir.join("a/b"))).contains("exists"));
    assert_eq!(fs::read(dir.join("a/b")).unwrap(), b"once");
}

/// Each step of the commit fails in turn, on a directory in its way.
#[test]
fn a_failed_commit_leaves_no_manifest() {
    let staged = format!("{SCRATCH}/{MANIFEST_NAME}");
    for obstacle in [&staged, PENDING, MARKER, MANIFEST_NAME] {
        let dir = Temp::new();
        let output = WorldOutput::begin(&dir).unwrap();
        let _ = fs::remove_file(dir.join(obstacle));
        fs::create_dir_all(dir.join(obstacle).join("in the way")).unwrap();
        output.commit(&manifest()).unwrap_err();
        assert!(!dir.join(MANIFEST_NAME).is_file(), "{obstacle}");
        assert!(WorldOutput::begin(&dir).is_err(), "{obstacle}");
    }
}
