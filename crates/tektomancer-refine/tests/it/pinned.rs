//! Digests of whole outputs, and what holds of every pinned block.

use crate::{climates, coast, golden, recipe9, samples, world};
use std::collections::BTreeSet;
use tektomancer_refine::coastwet::measure;
use tektomancer_refine::output::assemble;
use tektomancer_refine::render::render_png;
use tektomancer_refine::wfc::illegal_squares;
use tektomancer_refine::{synthetic, Block, Map};
use tektomancer_scene::CoverLevel;
use tektomancer_tactical::Library;

/// A block as the map the pipeline makes of it.
fn map(b: &Block) -> Map {
    assemble("block", &[b], b.origin.0, b.origin.1, 64, 64)
}

/// Everything a map serialises to.
pub fn bytes(map: &Map) -> Vec<u8> {
    serde_json::to_vec(&(&map.layout, &map.rules, &map.meta)).unwrap()
}

#[test]
fn blocks() {
    let cases = samples().iter().flat_map(|sample| {
        let case = |b: &Block| format!("{} {},{}", sample.name, b.cell.x, b.cell.y);
        sample.blocks.iter().map(move |b| (case(b), bytes(&map(b))))
    });
    golden::check("blocks", cases);
}

/// Water, ground and height fit each other, the rules state only what
/// refinement knows (logic/12 §scene-sidecar), the four corners of every
/// square form a tile, and the library draws every asset.
#[test]
fn every_block_is_consistent() {
    let dir = world::workspace().join("assets/tactical/placeholder");
    let library = Library::load(&dir).unwrap();
    for sample in samples() {
        for b in &sample.blocks {
            let at = format!("{} {:?}", sample.name, b.cell);
            let tiles = illegal_squares(65, &b.corners).is_empty();
            assert_eq!(tiles, !b.relaxed, "{at}");
            let map = map(b);
            map.layout.check(&library).unwrap();
            tektomancer_scene::build_scene(&map.layout, &library, 7, Some(&map.rules)).unwrap();
            for (sq, rule) in map.layout.squares.iter().zip(&map.rules.squares) {
                let depth = sq.water_depth_ft;
                let fits = match sq.ground.as_str() {
                    "water_deep" => depth >= 5,
                    "water_shallow" => (1..5).contains(&depth) && rule.difficult == Some(true),
                    _ => depth == 0,
                };
                assert!(fits && sq.elevation_ft % 5 == 0, "{at}: {sq:?}");
                let unstated = rule.blocks_movement.is_none() && rule.deck.is_none();
                let flags = [rule.difficult, rule.blocks_sight, rule.lightly_obscured];
                assert!(unstated && !flags.contains(&Some(false)), "{at}: {rule:?}");
                assert_eq!(rule.water_depth_ft, Some(depth));
                assert_ne!(rule.cover, Some(CoverLevel::None));
            }
            // Placements, and so the rules, are on 1/64 of a square.
            for item in &b.items {
                let off = [item.x, item.y].map(|v| (v * 64.0).fract());
                assert_eq!(off, [0.0; 2], "{at}");
            }
        }
    }
}

/// Debug images of the blocks that show every ground, plant and rock of the
/// samples between them.
#[test]
fn renders() {
    let (mut seen, mut cases) = (BTreeSet::new(), Vec::new());
    for sample in samples() {
        for b in &sample.blocks {
            let (map, before) = (map(b), seen.len());
            seen.extend(b.ground.iter().map(|ground| format!("{ground:?}")));
            seen.extend(b.items.iter().map(|item| format!("{:?}", item.asset)));
            if seen.len() > before {
                let name = format!("{} {},{}", sample.name, b.cell.x, b.cell.y);
                cases.push((name, render_png(&map, 3).unwrap()));
            }
        }
    }
    golden::check("renders", cases);
}

/// The coast and wetland statistics, which read every cell's ground weights.
#[test]
fn statistics() {
    let worlds = [
        ("synthetic", synthetic::world(42), 1),
        ("climates", climates(), 1),
        ("climates, recipe 9", recipe9(climates()), 2),
        ("coast", coast(), 1),
        ("coast, recipe 9", recipe9(coast()), 1),
    ];
    let cases = worlds.map(|(name, src, stride)| {
        let report = measure(&src, stride).unwrap();
        (name.to_owned(), serde_json::to_vec(&report).unwrap())
    });
    golden::check("statistics", cases);
}
