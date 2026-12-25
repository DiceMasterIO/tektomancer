//! Integration tests of the battle-map compositor and its asset libraries.
#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss
)]

#[path = "../../../../tests/support/gate.rs"]
mod gate;
#[path = "../../../../tests/support/golden.rs"]
mod golden;
#[path = "../../../../tests/support/temp.rs"]
mod temp;

mod libraries;
mod pinned;
mod scenes;
mod seams;
mod validate;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use tektomancer_tactical::catalog::{Asset, Catalog, WallRole};
use tektomancer_tactical::layout::{AssetRef, EdgeAxis, Placement, TacticalLayout, WallSegment};
use tektomancer_tactical::{render, Library, RenderOptions, Rgba, TacticalError};

type Images = BTreeMap<String, Rgba>;

fn placeholder_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/tactical/placeholder")
}

fn lib() -> &'static Library {
    static LIB: OnceLock<Library> = OnceLock::new();
    LIB.get_or_init(|| Library::load(&placeholder_dir()).unwrap())
}

/// The placeholder library's catalogue and images, to change.
fn parts() -> (Catalog, Images) {
    let catalog = lib().catalog.clone();
    let image = |a: &Asset| (a.id.clone(), lib().image(&a.id).unwrap().clone());
    let images = catalog.assets.iter().map(image).collect();
    (catalog, images)
}

fn library((catalog, images): (Catalog, Images)) -> Library {
    Library::from_parts(catalog, images).unwrap()
}

fn opts(ppsq: u32, lighting: bool) -> RenderOptions {
    RenderOptions {
        ppsq,
        grid: false,
        lighting,
    }
}

fn draw(l: &TacticalLayout, lib: &Library, o: RenderOptions) -> Rgba {
    render(l, lib, 7, &o).unwrap()
}

fn wall(x: u32, y: u32, axis: EdgeAxis, kind: WallRole, kit: &str) -> WallSegment {
    WallSegment {
        x,
        y,
        axis,
        kind,
        kit: kit.into(),
        tags: Vec::new(),
    }
}

fn put(l: &mut TacticalLayout, id: &str, x: f32, y: f32) {
    place(l, AssetRef::Id(id.into()), x, y);
}

fn place(l: &mut TacticalLayout, asset: AssetRef, x: f32, y: f32) {
    l.placements.push(Placement {
        asset,
        x,
        y,
        rotation: 0,
        mirror: false,
    });
}

/// The message of a refusal, with its variant's name in front.
fn refusal<T>(result: Result<T, TacticalError>) -> String {
    let error = result.err().expect("a refusal");
    let debug = format!("{error:?}");
    let kind: String = debug.chars().take_while(|c| c.is_alphanumeric()).collect();
    format!("{kind}: {error}")
}

#[test]
#[ignore = "release gate: tools/release-gates.sh"]
fn gate_tactical_64x64_128ppsq() {
    let layout = tektomancer_tactical::layouts::benchmark(64);
    // Warms the thread pool and the texture cache.
    draw(&layout, lib(), opts(16, true));
    gate::gate("tactical_64x64_128ppsq", 2_000, || {
        draw(&layout, lib(), RenderOptions::default())
    });
}
