//! Digests of whole windows, one per kind of way, crossing and water.

use crate::Scene;
use crate::{braids, bridge, climb, ferry, ford, golden, lake, road, sea, wet, wide_river};
use tektomancer_tactical::{placeholders, render, Library, RenderOptions};
use tektomancer_ways::fallback::degrade;
use tektomancer_ways::{CrossingKind, RoadClass, WaysOutput};

fn bytes(l: &tektomancer_tactical::TacticalLayout, out: &WaysOutput) -> Vec<u8> {
    serde_json::to_vec(&(l, &out.sidecar, &out.rules, &out.report)).unwrap()
}

/// Every road class at poor and rich wealth, crossing one another.
fn roads() -> Scene {
    use RoadClass::{Footpath, Highway, Road, Track};
    let mut all = Vec::new();
    for (i, class) in [Highway, Road, Track, Footpath].into_iter().enumerate() {
        let (id, y) = (i as u64, 12 + 22 * i as i64);
        let wealth = if i % 2 == 0 { 20 } else { 220 };
        all.push(road(1 + id, class, wealth, &[[-500, y], [600, y]]));
    }
    all.push(road(9, Highway, 128, &[[50, -300], [50, 300]]));
    Scene::new(all)
}

/// Name, scene, north-west square, width and height.
type Case = (&'static str, Scene, (i64, i64), u32, u32);

#[test]
fn windows() {
    let mut steep = climb();
    steep.ground.height = |x, y| 300.0 - 0.9 * y + 0.03 * x;
    let mut marsh = roads();
    marsh.ground.wet = true;
    let mut marsh_river = wet();
    marsh_river.ground.wet = true;
    let mut wooden = bridge();
    for r in &mut wooden.roads {
        (r.class, r.wealth) = (RoadClass::Track, 30);
    }
    wooden.crossings[0].road_class = RoadClass::Track;
    let stray = bridge().crossing(CrossingKind::Bridge, [60, 60], 20);
    let cases: [Case; 20] = [
        ("bridge", bridge(), (0, 0), 64, 64),
        ("bridge_and_signpost", bridge(), (-8, 0), 64, 48),
        ("wooden_bridge", wooden, (0, 0), 64, 64),
        ("orphan_crossing", stray, (0, 0), 64, 64),
        ("climb", climb(), (0, 0), 64, 64),
        ("too_steep", steep, (0, 0), 64, 64),
        ("ferry", ferry(), (0, 0), 64, 48),
        ("ford", ford(), (0, 0), 64, 48),
        ("roads", roads(), (0, 0), 64, 64),
        ("roads_on_marsh", marsh, (0, 0), 64, 64),
        ("raster_river", wet(), (0, 0), 160, 160),
        ("raster_river_on_marsh", marsh_river, (0, 0), 128, 128),
        ("braids", braids(), (80, 0), 64, 64),
        ("wide_river", wide_river(), (0, 0), 128, 64),
        ("strait", sea(false), (0, 0), 128, 64),
        ("strait_far_shore", sea(false), (224, 0), 128, 64),
        ("sound", sea(true), (0, 0), 128, 64),
        ("sound_far_shore", sea(true), (616, 0), 128, 64),
        ("lake_road", lake(false), (0, 0), 64, 64),
        ("lake_ferry", lake(true), (0, 0), 64, 64),
    ];
    golden::check(
        "windows",
        cases.map(|(case, scene, at, w, h)| {
            let (l, out) = scene.draw(at, w, h);
            (case.to_owned(), bytes(&l, &out))
        }),
    );
}

/// The placeholder library covers every canonical key; without some, each
/// degrades to the nearest and is recorded.
#[test]
fn missing_assets_degrade_and_are_recorded() {
    let mut scene = bridge().crossing(CrossingKind::Ferry, [50, 90], 20);
    scene
        .roads
        .push(road(9, RoadClass::Road, 90, &[[-400, 90], [400, 90]]));
    let (mut l, _) = scene.draw((0, 0), 64, 72);
    let (mut catalog, mut images) = placeholders::generate(placeholders::DEFAULT_SEED);
    let full = Library::from_parts(catalog.clone(), images.clone()).unwrap();
    l.check(&full).unwrap();
    let trimmed = [
        "prop.bridge_deck_stone",
        "prop.ferry_boat",
        "prop.signpost",
        "ground.flagstone.0",
        "ground.flagstone.1",
    ];
    for a in catalog
        .assets
        .iter()
        .filter(|a| trimmed.contains(&a.id.as_str()))
    {
        images.remove(&a.image);
    }
    catalog.assets.retain(|a| !trimmed.contains(&a.id.as_str()));
    let bare = Library::from_parts(catalog, images).unwrap();
    assert!(l.check(&bare).is_err());
    let log = degrade(&mut l, &bare).records();
    l.check(&bare).unwrap();
    let opts = RenderOptions {
        ppsq: 16,
        grid: false,
        lighting: false,
    };
    render(&l, &bare, 1, &opts).unwrap();
    golden::check(
        "fallback",
        [(
            "degraded".to_owned(),
            serde_json::to_vec(&(l, log)).unwrap(),
        )],
    );
}
