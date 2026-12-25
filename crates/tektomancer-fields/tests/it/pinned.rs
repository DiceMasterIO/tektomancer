//! Digests of whole windows, one case per kind of input.

use crate::{golden, whole};
use tektomancer_fields::degrade::adapt;
use tektomancer_fields::input::{LandUseGrid, Region, Road, RoadClass, Settlement, Tier};
use tektomancer_fields::overlay::paint_furrows;
use tektomancer_fields::supplement::{extend, placeholder_library, supplemented_library};
use tektomancer_fields::synthetic::{self, Scenario};
use tektomancer_fields::{generate, FieldsWindow};
use tektomancer_tactical::placeholders::{self, DEFAULT_SEED};
use tektomancer_tactical::{render_with, Library, RenderOptions, Style};

fn bytes(w: &FieldsWindow) -> Vec<u8> {
    let parts = (
        &w.layout,
        &w.sidecar,
        &w.rules,
        &w.owned,
        &w.fringe,
        &w.earthworks_ft,
    );
    serde_json::to_vec(&parts).unwrap()
}

/// The scenario `name` with `change` applied, on a smaller window.
fn drawn(name: &str, change: impl FnOnce(&mut Scenario)) -> Scenario {
    let mut s = synthetic::by_name(name).unwrap();
    (s.w, s.h) = (160, 160);
    change(&mut s);
    s
}

fn road(class: RoadClass, a: [f64; 2], b: [f64; 2]) -> Road {
    Road {
        class,
        points: vec![a, b],
    }
}

#[test]
fn windows() {
    let mut cases: Vec<(String, Scenario)> = synthetic::all()
        .into_iter()
        .map(|s| (s.name.to_owned(), s))
        .collect();
    let mut add = |case: &str, s: Scenario| cases.push((case.to_owned(), s));
    for culture in ["dwarf", "elf", "halfling", "highland"] {
        add(
            culture,
            drawn("hedge_country", |s| s.culture = culture.into()),
        );
    }
    for wealth in [20, 110, 230] {
        add(
            &format!("farm_wealth_{wealth}"),
            drawn("orchard_farmstead", |s| s.wealth = wealth),
        );
        add(
            &format!("mill_wealth_{wealth}"),
            drawn("watermill", |s| s.wealth = wealth),
        );
    }
    add("mixed_hills", drawn("quarry", |s| s.region = Region::Mixed));
    add(
        "upland_village",
        drawn("village_strips", |s| s.region = Region::Upland),
    );
    add(
        "no_land_use",
        drawn("hedge_country", |s| {
            s.landuse = LandUseGrid::filled((0, 0), 1, 1, None).unwrap();
        }),
    );
    add(
        "town_beside",
        drawn("hedge_country", |s| {
            let (x_m, y_m) = (s.origin_m[0] + 400.0, s.origin_m[1]);
            s.settlements = vec![Settlement {
                x_m,
                y_m,
                tier: Tier::Town,
                population: 3000,
            }];
        }),
    );
    add(
        "roads_over_mines",
        drawn("quarry", |s| {
            s.roads
                .push(road(RoadClass::Highway, [1900.0, 2050.0], [2200.0, 2050.0]));
            s.roads.push(road(
                RoadClass::Footpath,
                [2250.0, 1850.0],
                [2250.0, 2100.0],
            ));
        }),
    );
    golden::check(
        "windows",
        cases
            .iter()
            .map(|(case, s)| (case.clone(), bytes(&whole(s)))),
    );
}

/// Plan footprints and open water the caller knows better than the raster.
#[test]
fn windows_around_cores_and_water() {
    let core = |gx: i64, gy: i64| (gx - 3232).abs() <= 12 && (gy - 3232).abs() <= 12;
    let village = drawn("village_strips", |_| {});
    let mut inputs = village.inputs();
    inputs.cores = Some(&core);
    let origin = [5050.0 - 125.0, 5050.0 - 125.0];
    let cored = generate(&inputs, origin, 160, 160, 42).unwrap();

    let mill = drawn("watermill", |_| {});
    let mut inputs = mill.inputs();
    let open = |_: f64, y: f64| y > 2100.0;
    inputs.barrier_water = Some(&open);
    let banks = generate(&inputs, mill.origin_m, 160, 160, 42).unwrap();
    golden::check(
        "cores",
        [
            ("footprint".to_owned(), bytes(&cored)),
            ("open_water".to_owned(), bytes(&banks)),
        ],
    );
}

/// What the example draws: supplementary art, furrows and the fallbacks
/// of a library without hedges or farmland.
#[test]
fn drawings() {
    let win = whole(&drawn("hedge_country", |_| {}));
    let (full, added) = supplemented_library().unwrap();
    let opts = RenderOptions {
        ppsq: 16,
        grid: false,
        lighting: true,
    };
    let (layout, fewer) = adapt(&win.layout, &full);
    layout.check(&full).unwrap();
    let mut img = render_with(&layout, &full, 42, &opts, &Style::default()).unwrap();
    paint_furrows(&mut img, &layout, &win.sidecar, &full, 16);

    let (mut cat, mut images) = placeholders::generate(DEFAULT_SEED);
    let trimmed = |a: &tektomancer_tactical::Asset| {
        a.wall.as_ref().is_some_and(|w| w.kit == "hedge") || a.ground.as_deref() == Some("farmland")
    };
    for a in cat.assets.iter().filter(|a| trimmed(a)) {
        images.remove(&a.image);
    }
    cat.assets.retain(|a| !trimmed(a));
    let (_, supplement, _) = extend(&cat, &images, DEFAULT_SEED);
    let bare = Library::from_parts(cat, images).unwrap();
    let (degraded, fallbacks) = adapt(&win.layout, &bare);
    degraded.check(&bare).unwrap();
    let used = |k: &str| {
        fallbacks
            .iter()
            .find(|f| f.wanted == k)
            .and_then(|f| f.used.as_deref())
    };
    assert_eq!(
        (used("hedge"), used("farmland")),
        (Some("wattle"), Some("dirt"))
    );
    assert!(fewer.len() < fallbacks.len());
    placeholder_library().unwrap();

    let art: Vec<u8> = supplement.values().flat_map(|i| i.data.clone()).collect();
    golden::check(
        "drawings",
        [
            ("supplement_art".to_owned(), art),
            (
                "supplement_ids".to_owned(),
                serde_json::to_vec(&added).unwrap(),
            ),
            ("furrowed_render".to_owned(), img.data),
            (
                "degraded".to_owned(),
                serde_json::to_vec(&(degraded, fallbacks)).unwrap(),
            ),
        ],
    );
}
