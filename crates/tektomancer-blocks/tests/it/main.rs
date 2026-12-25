//! Battle maps composed of refined terrain, roads, fields and towns (logic/09
//! §reservations, §window-crop).
#![allow(clippy::unwrap_used, clippy::cast_precision_loss)]

#[path = "../../../../tests/support/golden.rs"]
mod golden;
#[path = "../../../../tests/support/society.rs"]
mod society;

mod claims;
mod rules;
mod windows;

use rayon::prelude::*;
use std::sync::{Arc, OnceLock};
use tektomancer_blocks::society::SocietyOverlays;
use tektomancer_blocks::{BlocksError, Composed, OverlayCtx, OverlayLayer, Pipeline};
use tektomancer_scene::{build_scene, RulesCell, Scene};
use tektomancer_tactical::layout::{AssetRef, EdgeAxis, Placement, WallSegment};
use tektomancer_tactical::Library;

/// The settled MICRO world and its blocks.
struct World {
    people: Arc<tektomancer_people::World>,
    society: SocietyOverlays,
    blocks: Pipeline,
}

fn world() -> &'static World {
    static WORLD: OnceLock<World> = OnceLock::new();
    WORLD.get_or_init(|| {
        let people = Arc::new(tektomancer_people::World::open(society::settled()).unwrap());
        World {
            society: SocietyOverlays::open(Arc::clone(&people)).unwrap(),
            blocks: Pipeline::new(Box::new(people.src.clone()), 64),
            people,
        }
    })
}

fn library() -> &'static Library {
    static LIBRARY: OnceLock<Library> = OnceLock::new();
    LIBRARY.get_or_init(|| {
        let root = society::world::workspace();
        Library::load(&root.join("assets/tactical/placeholder")).unwrap()
    })
}

fn wall(x: u32, y: u32, axis: EdgeAxis) -> WallSegment {
    WallSegment {
        x,
        y,
        axis,
        kind: tektomancer_tactical::WallRole::Run,
        kit: "stone".into(),
        tags: Vec::new(),
    }
}

fn prop(id: &str, x: f32, y: f32) -> Placement {
    Placement {
        asset: AssetRef::Id(id.into()),
        x,
        y,
        rotation: 0,
        mirror: false,
    }
}

/// The window of a whole cell.
fn whole((x, y): (i64, i64)) -> (i64, i64, u32, u32) {
    (x * 64, y * 64, 64, 64)
}

/// A composed cell of the world, and the same cell as nature left it.
struct Cell {
    name: &'static str,
    at: (i64, i64),
    map: Composed,
    bare: Composed,
}

fn cells() -> &'static [Cell] {
    static CELLS: OnceLock<Vec<Cell>> = OnceLock::new();
    CELLS.get_or_init(|| {
        // Before the workers start: one that built the world inside the pool
        // would wait for the rest, and they for it.
        let World {
            society, blocks, ..
        } = world();
        let library = library();
        let compose = |(name, at)| {
            let map = blocks.window(whole(at), library, Some(society)).unwrap();
            let bare = blocks.window(whole(at), library, None).unwrap();
            Cell {
                name,
                at,
                map,
                bare,
            }
        };
        let places = [
            ("city docks", (1_005, 1_021)),
            ("town wall", (707, 773)),
            ("town bridge", (826, 1_800)),
            ("castle", (824, 1_801)),
            ("steep village", (987, 1_798)),
            ("river village", (445, 831)),
            ("farm road", (506, 897)),
            ("bridge", (539, 842)),
            ("ford", (529, 682)),
            ("sea ferry", (784, 1_893)),
            ("lake ferry", (884, 1_405)),
            ("farmland", (590, 893)),
            ("mill", (997, 1_031)),
            ("mine", (895, 1_377)),
            ("coast", (427, 1_238)),
            ("mountain", (1_016, 912)),
        ];
        places.into_par_iter().map(compose).collect()
    })
}

fn cell(name: &str) -> &'static Cell {
    cells().iter().find(|c| c.name == name).unwrap()
}

fn scene(map: &Composed) -> Scene {
    build_scene(
        &map.layout,
        library(),
        world().blocks.seed(),
        Some(&map.rules),
    )
    .unwrap()
}

/// What one overlay says of a cell, before the others are laid over it.
fn layer(
    cell: &Cell,
    of: fn(&SocietyOverlays, &OverlayCtx) -> Result<Option<OverlayLayer>, BlocksError>,
) -> Option<OverlayLayer> {
    let ctx = OverlayCtx {
        gsx0: cell.at.0 * 64,
        gsy0: cell.at.1 * 64,
        width: 64,
        height: 64,
        seed: world().blocks.seed(),
        base: &cell.bare.layout,
        library: library(),
    };
    of(&world().society, &ctx).unwrap()
}

/// A text field of a rule cell's extension.
fn ext<'a>(cell: &'a RulesCell, key: &str) -> Option<&'a str> {
    cell.ext.as_ref()?.get(key)?.as_str()
}

/// Layout, rules, scene and claims of whole composed cells.
#[test]
fn composed_cells() {
    let mut cases = Vec::new();
    for Cell { name, map, .. } in cells() {
        let claims: Vec<_> = map.owners.iter().map(|o| o.name()).collect();
        let parts = [
            ("layout", serde_json::to_vec(&map.layout)),
            ("rules", serde_json::to_vec(&map.rules)),
            ("scene", serde_json::to_vec(&scene(map))),
            (
                "claims",
                serde_json::to_vec(&(claims, &map.overlays, &map.meta)),
            ),
        ];
        cases.extend(parts.map(|(part, json)| (format!("{name}, {part}"), json.unwrap())));
    }
    golden::check("cells", cases);
}
