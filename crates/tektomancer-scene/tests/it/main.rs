//! Integration tests of the game-facing scene data.
#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss
)]

#[path = "../../../../tests/support/golden.rs"]
mod golden;

mod pinned;
mod refuse;
mod rules;

use std::path::Path;
use std::sync::OnceLock;
use tektomancer_scene::{build_scene, RulesSidecar, Scene};
use tektomancer_tactical::catalog::WallRole;
use tektomancer_tactical::layout::{AssetRef, EdgeAxis, Placement, WallSegment};
use tektomancer_tactical::{Library, TacticalLayout};

fn lib() -> &'static Library {
    static LIB: OnceLock<Library> = OnceLock::new();
    LIB.get_or_init(|| {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/tactical/placeholder");
        Library::load(&dir).unwrap()
    })
}

/// The placeholder with the timber door tagged secret.
fn secret_library() -> Library {
    let mut catalog = lib().catalog.clone();
    for a in &mut catalog.assets {
        if a.id == "wall.timber.door" {
            a.tags
                .free
                .push(tektomancer_scene::walls::SECRET_TAG.into());
        }
    }
    let images = (catalog.assets.iter())
        .map(|a| (a.id.clone(), lib().image(&a.id).unwrap().clone()))
        .collect();
    Library::from_parts(catalog, images).unwrap()
}

/// A map drawn as text, `2w + 1` by `2h + 1` characters. Squares sit at odd
/// columns and rows, wall edges between them.
///
/// Edges: `|` `-` wall, `D` door, `W` window, `G` gate. Squares: `B` barrel,
/// `C` crate, `R` boulder, `T` oak, `b` bush, `~` 3 ft of water, `=` 5 ft,
/// `h` 10 ft up, `H` dense cover by sidecar. `@` marks a plain square that
/// questions are asked from.
struct Map {
    layout: TacticalLayout,
    rules: RulesSidecar,
    from: (u32, u32),
}

impl Map {
    fn new(rows: &[&str]) -> Self {
        let (w, h) = (rows[0].len() as u32 / 2, rows.len() as u32 / 2);
        let mut m = Self {
            layout: TacticalLayout::new("drawn", w, h, "grass"),
            rules: RulesSidecar::empty(w, h),
            from: (0, 0),
        };
        for (row, line) in rows.iter().enumerate() {
            for (col, c) in line.chars().enumerate() {
                let (x, y) = (col as u32 / 2, row as u32 / 2);
                match (row % 2, col % 2) {
                    (1, 1) => m.square(x, y, c),
                    (1, 0) => m.edge(EdgeAxis::Vertical, x, y, c),
                    (0, 1) => m.edge(EdgeAxis::Horizontal, x, y, c),
                    _ => {}
                }
            }
        }
        m
    }

    fn edge(&mut self, axis: EdgeAxis, x: u32, y: u32, c: char) {
        let kind = match c {
            '|' | '-' => WallRole::Run,
            'D' => WallRole::Door,
            'W' => WallRole::Window,
            'G' => WallRole::Gate,
            _ => return,
        };
        self.layout.walls.push(WallSegment {
            x,
            y,
            axis,
            kind,
            kit: "stone".into(),
            tags: Vec::new(),
        });
    }

    fn square(&mut self, x: u32, y: u32, c: char) {
        let id = match c {
            'B' => "prop.barrel",
            'C' => "prop.crate",
            'R' => "veg.boulder",
            'T' => "veg.tree_oak",
            'b' => "veg.bush",
            _ => "",
        };
        if !id.is_empty() {
            self.put(id, x as f32 + 0.5, y as f32 + 0.5);
        }
        let square = self.layout.square_mut(x, y).unwrap();
        match c {
            '~' => square.water_depth_ft = 3,
            '=' => square.water_depth_ft = 5,
            'h' => square.elevation_ft = 10,
            'H' => self.rules.cell_mut(x, y).unwrap().blocks_sight = Some(true),
            '@' => self.from = (x, y),
            _ => {}
        }
    }

    fn put(&mut self, id: &str, x: f32, y: f32) {
        self.layout.placements.push(Placement {
            asset: AssetRef::Id(id.into()),
            x,
            y,
            rotation: 0,
            mirror: false,
        });
    }

    fn scene(&self) -> Scene {
        build_scene(&self.layout, lib(), 1, Some(&self.rules)).unwrap()
    }
}
