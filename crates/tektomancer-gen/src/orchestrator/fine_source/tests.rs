use super::*;
use crate::orchestrator::tests::fixtures::{refusal, world};

const ALL: FineSourceLimits = FineSourceLimits {
    max_ram_bytes: u128::MAX,
    max_file_bytes: u128::MAX,
};

/// 64 km take 1,639 steps of 39.0625 m, and 65 km 1,664 without a rest.
/// MICRO, 102 × 204 km, ends with its last cells at 102.3 and 204.7 km.
#[test]
fn a_source_covers_the_world_and_its_fringe() {
    for (config, nodes, transform) in [
        (world(64, 64), (1_640, 1_640), (2_048, 2_048)),
        (world(65, 70), (1_665, 1_793), (2_048, 2_048)),
        (GenerateConfig::MICRO, (2_620, 5_242), (4_096, 8_192)),
    ] {
        let plan = admit(config, ALL).unwrap();
        assert_eq!((plan.fine_width, plan.fine_height), nodes);
        assert_eq!((plan.fft_width, plan.fft_height), transform);
    }
    // A transform axis has at most 32,768 samples.
    admit(world(1_279, 64), ALL).unwrap();
    assert!(refusal(admit(world(1_280, 64), ALL)).contains("32768 samples"));
}

/// Of the RAM, 28 bytes belong to each of 2,048² transform samples; the rest
/// is a column, the 1 km grid, macro rows, an output row and buffers.
#[test]
fn a_source_stays_in_its_limits() {
    let rows = 16 * 2_048 + 4 * 64 * 64 + 32 * 642 + 4 * 1_640;
    let ram = 28 * 2_048 * 2_048 + rows + 65_536 + (10 << 20);
    let file = 88 + 4 * 1_640 * 1_640;
    let admit = |max_ram_bytes, max_file_bytes| {
        let limits = FineSourceLimits {
            max_ram_bytes,
            max_file_bytes,
        };
        admit(world(64, 64), limits)
    };
    let plan = admit(ram, file).unwrap();
    assert_eq!((plan.admitted_peak_ram_bytes, plan.file_bytes), (ram, file));
    assert!(refusal(admit(ram - 1, file)).starts_with("fine source RAM requires"));
    assert!(refusal(admit(ram, file - 1)).starts_with("fine source file requires"));
}
