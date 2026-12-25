use super::*;
use crate::orchestrator::tests::fixtures::{refusal, world};
use crate::{golden, temp::Temp};

/// The default limits admit the default world with its staged files, and the
/// 194,453 closed basins counted in seed 42's.
#[test]
fn the_default_world_fits_the_default_limits() {
    let config = GenerateConfig::default();
    let limits = FineDeliveryLimits::default();
    assert!(limits.world.max_closed_leaves >= 194_453);
    let file = fine_source::admit(config, limits.source)
        .unwrap()
        .file_bytes;
    let file = u64::try_from(file).unwrap();
    let mut world = limits.world;
    world.combined_scratch_bytes -= 2 * file;
    let left = fine_world::admit_bytes(file, config, world).ok().unwrap();
    let scratch = Path::new("/worlds/one/.tektomancer-hydrology-scratch");
    generation_limits::admit(config, scratch, left.remaining).unwrap();
}

#[test]
fn a_stage_removes_itself_alone() {
    let dir = Temp::new();
    fs::write(dir.join("mine"), "kept").unwrap();
    for remove in [true, false] {
        let stage = SourceStage::create(&dir.join("world")).unwrap();
        fs::write(stage.source(), "candidate").unwrap();
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 2);
        match remove {
            true => stage.remove().unwrap(),
            false => drop(stage),
        }
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 1);
        assert_eq!(fs::read(dir.join("mine")).unwrap(), b"kept");
    }
}

/// No whole world of recipe 4 is pinned elsewhere: its climate, drainage and
/// relief all come from this file. Valleys lower land, never to the sea, and
/// leave the sea bed alone.
#[test]
fn the_recipe_4_terrain_is_pinned() {
    let (dir, config) = (Temp::new(), world(64, 64));
    let limits = FineDeliveryLimits::default().source;
    let stage = SourceStage::create(&dir.join("world")).unwrap();
    let grid = generate_continent_attempt_fine(12, config, 0);
    fine_source::generate(12, 0, config, &grid, &stage.source(), limits).unwrap();
    let raw = fs::read(stage.source()).unwrap();
    carve_valleys(&stage, 12, config, 1 << 20).unwrap();
    assert!(!stage.valleys().exists());
    let carved = fs::read(stage.source()).unwrap();
    let heights = |file: &[u8]| {
        let nodes = file[88..].as_chunks::<4>().0.iter();
        nodes.map(|mm| i32::from_le_bytes(*mm)).collect::<Vec<_>>()
    };
    for (before, after) in heights(&raw).into_iter().zip(heights(&carved)) {
        assert!(after == before || (1..before).contains(&after));
    }
    let files = [("raw".into(), raw), ("carved".into(), carved)];
    golden::check("orch_recipe4", files);
    let mut reader = fine_input::open(&stage.source()).unwrap();
    let mut read = |bytes| fine_input::continent(&mut reader, config, bytes);
    assert!(refusal(read(4 * 64 * 64 - 1)).contains("needs 16384 bytes"));
    let candidate = read(4 * 64 * 64).unwrap();
    preflight(&candidate, config, FineRecipe::Valleys).unwrap();
    // The macro grid must be the world's.
    let other = generate_continent_attempt_fine(12, world(65, 64), 0);
    let refused = fine_source::generate(12, 0, config, &other, &dir.join("x"), limits);
    assert!(refusal(refused).contains("macro grid dimensions"));
}
