//! Windows on one map (logic/09 Invariants 3 and 10): the same squares
//! whatever window shows them, and the windows that are refused.

use crate::{cell, golden, library, prop, wall, whole, world};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use tektomancer_blocks::crop::{self, snap};
use tektomancer_blocks::demo::DemoOverlays;
use tektomancer_blocks::sites::{Entrance, SiteOverlays, CLEAR};
use tektomancer_blocks::{BlocksError, Composed, Cut, Overlays, Owner, Pipeline};
use tektomancer_core::{biome::Frame, water::PanKind, ShoreClass};
use tektomancer_refine::source::{Edge, LakeInfo};
use tektomancer_refine::synthetic::{self, GRASS_CELL};
use tektomancer_refine::{refine_block, CellKey, GridSource, RefineError, Source};
use tektomancer_tactical::layout::{AssetRef, EdgeAxis, TacticalLayout};

/// Everything two windows must agree on, in one order.
fn shown(map: &Composed) -> impl PartialEq + std::fmt::Debug {
    let mut layout = map.layout.clone();
    layout.name.clear();
    layout.placements.sort_by_key(|p| format!("{p:?}"));
    layout.lights.sort_by_key(|l| format!("{l:?}"));
    (layout, map.rules.clone(), map.owners.clone())
}

fn cut((x, y): (u32, u32), side: u32) -> Cut {
    let (w, h) = (side, side);
    Cut { x, y, w, h }
}

/// A cell alone is the cell cut from a wider window that has its borders
/// inside, border walls and overhanging trees included (review 3.5-8).
#[test]
fn a_cell_is_the_same_in_any_window() {
    let w = world();
    for name in ["river village", "farmland"] {
        let c = cell(name);
        let (x, y, ..) = whole(c.at);
        let wide = (x - 24, y - 17, 112, 104);
        let wide = w.blocks.window(wide, library(), Some(&w.society)).unwrap();
        assert!(
            shown(&wide.cut(cut((24, 17), 64), "")) == shown(&c.map),
            "{name}"
        );
    }
}

/// The samples the server shows on request, on synthetic ground.
#[test]
fn demo_overlays() {
    let blocks = Pipeline::new(Box::new(synthetic::world(42)), 64);
    let demo = DemoOverlays::at_cell(GRASS_CELL.x, GRASS_CELL.y);
    let (x, y, ..) = whole((GRASS_CELL.x - 1, GRASS_CELL.y - 1));
    let window = |at, overlays| blocks.window(at, library(), overlays).unwrap();
    let wide = window((x, y, 160, 128), Some(&demo as &dyn Overlays));
    let part = window((x + 64, y + 32, 64, 64), Some(&demo));
    assert!(shown(&wide.cut(cut((64, 32), 64), "")) == shown(&part));
    assert_eq!(wide.overlays, ["ways", "fields", "town"]);
    let json = serde_json::to_vec(&(&wide.layout, &wide.rules, &wide.meta)).unwrap();
    golden::check("demo", [("village".into(), json)]);
    // Without overlays a cell is the refined block.
    let bare = window(whole((GRASS_CELL.x, GRASS_CELL.y)), None);
    let block = refine_block(&synthetic::world(42), GRASS_CELL).unwrap();
    assert_eq!(bare.layout.squares, block.layout.squares);
    assert_eq!(bare.layout.placements, block.layout.placements);
    assert_eq!((&*bare.layout.name, bare.overlays.len()), ("cell_6_10", 0));
}

/// An entrance stands on clear dry ground, the same in every window, and
/// leaves windows without one as they were (logic/18 §site-entrance).
#[test]
fn entrances_stand_on_clear_ground() {
    let c = cell("steep village");
    let (x, y, ..) = whole(c.at);
    let w = world();
    let overlays = |cave, gsx| {
        let people = Arc::clone(&w.people);
        let inner = tektomancer_blocks::society::SocietyOverlays::open(people).unwrap();
        let entrance = Entrance {
            gsx,
            gsy: y + 40,
            cave,
        };
        SiteOverlays::new(Some(Arc::new(inner)), vec![entrance])
    };
    let window = |at, sites: &SiteOverlays| w.blocks.window(at, library(), Some(sites)).unwrap();
    for (cave, prop) in [(false, "prop.site_entrance"), (true, "prop.cave_mouth")] {
        let sites = overlays(cave, x + 20);
        let map = window(whole(c.at), &sites);
        assert_eq!(map.overlays.last(), Some(&"site"));
        let prop = AssetRef::Id(prop.into());
        assert!(map.layout.placements.iter().any(|p| p.asset == prop));
        for (dx, dy) in (-CLEAR..=CLEAR).flat_map(|x| (-CLEAR..=CLEAR).map(move |y| (x, y))) {
            let i = usize::try_from((40 + dy) * 64 + 20 + dx).unwrap();
            let (square, rule) = (&map.layout.squares[i], &map.rules.squares[i]);
            let free = rule.blocks_movement != Some(true) && rule.difficult != Some(true);
            assert!(free && square.water_depth_ft == 0, "{dx},{dy}: {rule:?}");
            assert_eq!(map.owners[i], Owner::Site);
        }
        let part = window((x + 8, y + 16, 40, 40), &sites);
        assert!(shown(&map.cut(cut((8, 16), 40), "")) == shown(&part));
    }
    assert!(shown(&window(whole(c.at), &overlays(true, x + 9_000))) == shown(&c.map));
}

/// A cut keeps the walls on all four of its edges and what is anchored in it,
/// at positions every window rounds alike.
#[test]
fn a_cut_keeps_its_borders_and_anchors() {
    let barrel = |x, y| prop("prop.barrel", x, y);
    let mut layout = TacticalLayout::new("t", 8, 8, "grass");
    layout.origin = Some([100, 200]);
    let (across, down) = (EdgeAxis::Horizontal, EdgeAxis::Vertical);
    layout.walls = vec![wall(2, 2, down), wall(6, 3, down), wall(3, 6, across)];
    layout.walls.extend([wall(7, 3, down), wall(1, 3, across)]);
    layout.placements = vec![barrel(2.0, 2.0), barrel(6.0, 3.5), barrel(5.5, 5.984_375)];
    let cut = crop::layout(&layout, cut((2, 2), 4), "c");
    let walls = [wall(0, 0, down), wall(4, 1, down), wall(1, 4, across)];
    assert_eq!((cut.origin, cut.squares.len()), (Some([102, 202]), 16));
    assert_eq!(cut.walls, walls);
    assert_eq!(cut.placements, [barrel(0.0, 0.0), barrel(3.5, 3.984_375)]);
    // One anchor seen from windows either side of it.
    let seen = [snap(79_656, 23.999_99), snap(79_680, -0.000_01)];
    assert_eq!(seen, [24.0, 0.0]);
}

#[test]
fn windows_too_large_or_off_the_world_are_refused() {
    let blocks = Pipeline::new(Box::new(synthetic::world(42)), 1).with_art_seed(9);
    let world = (blocks.seed(), blocks.art_seed(), blocks.cells());
    assert_eq!(world, (42, 9, (16, 16)));
    let edge = 16 * 64;
    for (x, y, w, h) in [
        (0, 0, 0, 8),
        (0, 0, 8, 0),
        (0, 0, 273, 8),
        (0, 0, 8, 273),
        (-1, 0, 8, 8),
        (0, -1, 8, 8),
        (edge - 7, 0, 8, 8),
        (0, edge - 7, 8, 8),
    ] {
        let refused = blocks.window((x, y, w, h), library(), None).unwrap_err();
        assert!(matches!(refused, BlocksError::Window { .. }), "{refused}");
    }
    let last = (edge - 8, edge - 8, 8, 8);
    let last = blocks.window(last, library(), None).unwrap();
    assert_eq!(last.layout.name, "window_1016_1016_8x8");
    let sea = |x, y| blocks.is_open_sea(CellKey::new(x, y)).unwrap();
    assert_eq!([sea(5, 15), sea(5, 13), sea(6, 10)], [true, false, false]);
}

/// A world whose layers can fail to read, noting the threads that read it.
struct Failing {
    inner: GridSource,
    broken: Arc<AtomicBool>,
    pooled: Arc<Mutex<Vec<bool>>>,
}

macro_rules! forward {
    ($($name:ident($($arg:ident: $kind:ty),*) -> $out:ty;)*) => {
        $(fn $name(&self, $($arg: $kind),*) -> $out {
            self.inner.$name($($arg),*)
        })*
    };
}

impl Source for Failing {
    fn cell(&self, at: CellKey) -> Result<tektomancer::Cell, RefineError> {
        let pooled = rayon::current_thread_index().is_some();
        self.pooled.lock().unwrap().push(pooled);
        if self.broken.load(Relaxed) && at.x > 6 {
            return Err(RefineError::Poisoned);
        }
        self.inner.cell(at)
    }
    forward! {
        seed() -> u64;
        cells_wide_high() -> (i64, i64);
        has_shore() -> bool;
        biome_frame() -> Frame;
        lake(at: CellKey) -> Result<Option<LakeInfo>, RefineError>;
        edges_touching(at: CellKey) -> Result<Vec<Edge>, RefineError>;
        fine_mm(x: i64, y: i64) -> Result<Option<i32>, RefineError>;
        pan(at: CellKey) -> Result<Option<PanKind>, RefineError>;
        shore(at: CellKey) -> Result<ShoreClass, RefineError>;
        thalweg(at: CellKey) -> Result<Option<(i16, i16)>, RefineError>;
    }
}

/// A block that cannot be refined fails the window and is not kept, so the
/// window works once the world can be read. Refinement stays on the shared
/// pool, never on threads of its own (review 3.6-12).
#[test]
fn a_failed_window_leaves_the_cache_usable() {
    let (broken, pooled) = (Arc::new(AtomicBool::new(true)), Arc::default());
    let source = Failing {
        inner: synthetic::world(42),
        broken: Arc::clone(&broken),
        pooled: Arc::clone(&pooled),
    };
    let blocks = Pipeline::new(Box::new(source), 3);
    let window = || blocks.window((2 * 64, 64, 128, 64), library(), None);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build();
    pool.unwrap().install(|| {
        assert!(matches!(window(), Err(BlocksError::Refine(_))));
        broken.store(false, Relaxed);
        let fresh = Pipeline::new(Box::new(synthetic::world(42)), 64);
        let expected = fresh.window((2 * 64, 64, 128, 64), library(), None);
        assert_eq!(window().unwrap(), expected.unwrap());
        assert_eq!(window().unwrap(), window().unwrap());
    });
    let pooled = pooled.lock().unwrap();
    assert!(pooled.len() > 100 && pooled.iter().all(|&p| p));
}
