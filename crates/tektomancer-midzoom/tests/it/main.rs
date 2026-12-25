//! Relief between the world map and the battle maps (logic/17).
#![allow(clippy::unwrap_used, clippy::cast_precision_loss)]

#[path = "../../../../tests/support/gate.rs"]
mod gate;
#[path = "../../../../tests/support/golden.rs"]
mod golden;
#[path = "../../../../tests/support/society.rs"]
mod society;
#[path = "../../../../tests/support/temp.rs"]
mod temp;

mod exports;
mod land;
mod nodes;
mod tiles;

use std::path::Path;
use std::sync::{Arc, OnceLock};
use tektomancer::World;
use tektomancer_blocks::society::SocietyOverlays;
use tektomancer_midzoom::{Landscape, Pyramid, ReliefWorld};

/// The pyramid of the MICRO world: relief starts at level 5, 25 m a pixel,
/// and level 9 has a pixel per square.
const PYRAMID: Pyramid = Pyramid {
    max_zoom: 4,
    areas_wide: 2,
    areas_high: 4,
};

fn relief(dir: &Path) -> ReliefWorld {
    ReliefWorld::new(Arc::new(World::load(dir).unwrap())).unwrap()
}

/// The MICRO world with terrain and water only.
fn plain() -> &'static ReliefWorld {
    static PLAIN: OnceLock<ReliefWorld> = OnceLock::new();
    PLAIN.get_or_init(|| relief(society::world::plain()))
}

/// The settled MICRO world.
struct Settled {
    overlays: Arc<SocietyOverlays>,
    land: Landscape,
    relief: ReliefWorld,
}

fn settled() -> &'static Settled {
    static SETTLED: OnceLock<Settled> = OnceLock::new();
    SETTLED.get_or_init(|| {
        let people = tektomancer_people::World::open(society::settled()).unwrap();
        let overlays = Arc::new(SocietyOverlays::open(Arc::new(people)).unwrap());
        let land = Landscape::new(Arc::clone(&overlays));
        let relief = relief(society::settled()).with_landscape(land.clone());
        Settled {
            overlays,
            land,
            relief,
        }
    })
}

/// The top-left pixel of a cell at level 9.
fn corner(cell: (i64, i64)) -> (i64, i64) {
    (cell.0 * 64, cell.1 * 64)
}
