use super::*;
use crate::orchestrator::fine_source::FINE_SPACING_UM;
use crate::orchestrator::generate_world_from_formed_terrain;
use crate::orchestrator::tests::fixtures::{refusal, terrain, world, Bad};
use crate::temp::Temp;
use std::fs;
use tektomancer_core::FineTerrainDescriptor;

/// 800,000 bytes under MICRO: 2,117,960 samples, each a cold read of two
/// rows; four passes over the file, and two over the shore layer beside it.
#[test]
fn a_fine_terrain_is_charged_before_it_is_copied() {
    let samples = 1_024 * 2_048 + 102 * 204;
    let shore = 100_000 + (1 << 20);
    let exact = HydrologyLimits {
        ram_bytes: (1 << 20) + 65_536,
        global_io_bytes: 4 * 800_000 + 2 * shore + (u128::from(samples) << 20),
        global_io_operations: 8 * samples + 8 * 13 + 64,
        global_event_operations: 64 * samples + 800_000,
        ..HydrologyLimits::default()
    };
    let admit = |limits| admit_bytes(800_000, GenerateConfig::MICRO, limits);
    let left = admit(exact).ok().unwrap().remaining;
    assert_eq!((left.ram_bytes, left.global_io_bytes), (0, 0));
    let (calls, work) = (left.global_io_operations, left.global_event_operations);
    assert_eq!((calls, work), (0, 0));
    let short: [Bad<HydrologyLimits>; 4] = [
        (|l| l.ram_bytes -= 1, "fine reader RAM"),
        (|l| l.global_io_bytes -= 1, "fine terrain I/O bytes"),
        (|l| l.global_io_operations -= 1, "fine terrain I/O oper"),
        (|l| l.global_event_operations -= 1, "fine terrain sampl"),
    ];
    for (shorten, stage) in short {
        let mut limits = exact;
        shorten(&mut limits);
        assert!(refusal(admit(limits)).starts_with(stage));
    }
}

/// A terrain that does not hold the world is refused without a manifest, and
/// leaves a directory that needs a clean rerun.
#[test]
fn a_bad_terrain_never_becomes_a_world() {
    let dir = Temp::new();
    let source = dir.join("source.terrain");
    let generate = |recipe_version, out: &str| {
        let recipe = FineTerrainDescriptor {
            recipe_version,
            attempt: 0,
        };
        let (config, out, limits) = (world(64, 64), dir.join(out), HydrologyLimits::default());
        refusal(generate_world_from_formed_terrain(
            1, recipe, config, &source, &out, limits, None,
        ))
    };
    for (x_um, spacing, nodes, height, reason) in [
        (0, 1_000_000_000, 66, 1, "39.0625 m spacing"),
        (-1, FINE_SPACING_UM, 2, 1, "origin zero"),
        (0, FINE_SPACING_UM, 1_639, 1, "does not cover"),
        (0, FINE_SPACING_UM, 1_640, 0, "after 1 candidate(s)"),
    ] {
        terrain(&source, [x_um, 0], spacing, [nodes; 2], |_, _| height);
        let refused = generate(9, reason);
        assert!(refused.contains(reason), "{refused}");
        assert!(!dir.join(reason).join("world.json").exists());
        assert!(generate(9, reason).contains("not empty"));
    }
    for unknown in [0, 10] {
        assert!(generate(unknown, "unknown").contains("unsupported"));
    }
    assert!(!dir.join("unknown").exists());
}

/// Its size, or that of the shore layer beside it, is not what was admitted.
#[test]
fn a_changed_source_is_refused() {
    let dir = Temp::new();
    let source = dir.join("source.terrain");
    fs::write(&source, "no terrain").unwrap();
    let copy = |admitted, out: &str| {
        let (out, config) = (dir.join(out), world(64, 64));
        let admission = admit_bytes(admitted, config, HydrologyLimits::default());
        let output = WorldOutput::begin(&out).unwrap();
        let copied = copy_and_open(&source, &output, &out, config, &admission.ok().unwrap());
        refusal(copied)
    };
    assert!(copy(9, "longer").contains("grew"));
    assert!(copy(11, "shorter").starts_with("failed writing"));
    let shore = File::create(shore_sidecar(&source)).unwrap();
    for (more, reason) in [(0, "terrain I/O failed"), (1, "exceeds its admitted size")] {
        shore.set_len(shore_allowance(10) + more).unwrap();
        assert!(copy(10, reason).contains(reason));
    }
}
