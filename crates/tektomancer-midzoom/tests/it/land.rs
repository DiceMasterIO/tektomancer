//! Worked land on relief tiles is the battle map's (logic/17 §land and
//! Invariant 8).

use crate::{corner, golden, settled, Settled, PYRAMID};
use std::collections::BTreeMap;
use tektomancer_blocks::Pipeline;
use tektomancer_fields::geom::{Sq, SQUARE_M};
use tektomancer_fields::partition::PartitionInputs;
use tektomancer_fields::synthetic;
use tektomancer_midzoom::land::fields::Parcels;
use tektomancer_midzoom::land::roads::{PixelGrid, RoadRaster};
use tektomancer_midzoom::LandWindow;
use tektomancer_people::terrain::Surroundings;
use tektomancer_scene::RulesCell;
use tektomancer_tactical::layout::{EdgeAxis, WallSegment};
use tektomancer_tactical::Library;
use tektomancer_ways::{Feature, Road, RoadClass};

const SEED: u64 = 7;

/// The squares on both sides of a wall in a map `width` wide.
fn sides(wall: &WallSegment, width: u32) -> Option<[usize; 2]> {
    let (x, y) = (wall.x, wall.y);
    let (dx, dy) = match wall.axis {
        EdgeAxis::Vertical => (1, 0),
        EdgeAxis::Horizontal => (0, 1),
    };
    let index = |x: u32, y: u32| (x < width && y < width).then_some((y * width + x) as usize);
    Some([index(x.checked_sub(dx)?, y.checked_sub(dy)?)?, index(x, y)?])
}

/// Every tactical field is one parcel, and every wall between two fields
/// stands on a parcel's edge. A point's parcel is the same in every window.
#[test]
fn parcels_are_the_tactical_fields() {
    let scene = synthetic::hedge_country();
    let inputs = scene.inputs();
    let map = tektomancer_fields::generate(&inputs, scene.origin_m, 256, 256, SEED).unwrap();
    let [x0, y0] = map.layout.origin.unwrap();
    let inputs = PartitionInputs::from(&inputs);
    let parcels = |around| Parcels::build(&inputs, SEED, around);
    let around = parcels((x0 - 300, y0 - 200, x0 + 356, y0 + 456));
    let part = parcels((x0 + 100, y0 + 60, x0 + 200, y0 + 180));
    let parcel = |from: &Parcels, i: usize| {
        let [x, y] = [i % 256, i / 256].map(|v| i64::try_from(v).unwrap());
        let hit = from.at(Sq::new(x0 + x, y0 + y).centre()).unwrap();
        let beyond = hit.other.and_then(|site| from.site_key(site));
        (from.site_key(hit.site), beyond, hit.edge_m)
    };
    let field = |i: usize| map.sidecar.squares[i].field.as_ref();
    let mut sites = BTreeMap::new();
    for i in 0..256 * 256 {
        let site = parcel(&around, i).0;
        if let Some(name) = field(i) {
            assert_eq!(*sites.entry(name).or_insert(site), site, "field {name}");
        }
        if (100..200).contains(&(i % 256)) && (60..180).contains(&(i / 256)) {
            assert_eq!(parcel(&around, i), parcel(&part, i), "square {i}");
        }
    }
    let mut between = 0;
    for wall in &map.layout.walls {
        let Some([a, b]) = sides(wall, 256) else {
            continue;
        };
        if field(a).is_some() && field(b).is_some() && field(a) != field(b) {
            assert_ne!(parcel(&around, a).0, parcel(&around, b).0, "{wall:?}");
            between += 1;
        }
    }
    let fields = sites.len();
    assert!(fields > 20 && between > 500, "{fields} {between}");
}

/// Level ground of 2 km a side.
fn level() -> Surroundings {
    Surroundings {
        origin: (0, 0),
        size: (20, 20),
        height_m: vec![20.0; 400],
        open_water: vec![false; 400],
        edges: Vec::new(),
        pieces: Vec::new(),
        bins: vec![Vec::new(); 400],
    }
}

fn roads() -> Vec<Road> {
    let highway = [[200, 300], [700, 500], [1_000, 450], [1_400, 900]];
    let track = [[700, 500], [800, 900], [600, 1_300]];
    let path = [[300, 1_200], [900, 1_100], [1_300, 1_250]];
    let courses = [
        (RoadClass::Highway, highway.to_vec()),
        (RoadClass::Track, track.to_vec()),
        (RoadClass::Footpath, path.to_vec()),
        (RoadClass::Road, vec![[100, 1_400], [1_500, 1_400]]),
    ];
    let road = |(id, (class, course))| Road {
        id,
        class,
        segments: vec![course],
        wealth: 128,
    };
    (1..).zip(courses).map(road).collect()
}

fn raster(origin: (i64, i64), side: usize, pixel_m: f64) -> RoadRaster {
    let size = (side, side);
    let grid = PixelGrid {
        origin,
        size,
        pixel_m,
    };
    RoadRaster::build(grid, &roads(), &level(), SEED, &|gx, _| gx == 500)
}

/// At a pixel per square roads cover the squares the battle map paves;
/// field walls stand back one pixel from them.
#[test]
fn roads_are_the_tactical_roads() {
    let relief = raster((192, 192), 640, SQUARE_M);
    let mut layout = tektomancer_tactical::TacticalLayout::new("t", 640, 640, "grass");
    let ground = tektomancer_ways::FnTerrain {
        height: |_: f64, _: f64| 20.0,
        channels: Vec::new(),
    };
    let ways = tektomancer_ways::apply_ways(&mut layout, [300.0; 2], &roads(), &[], &ground, SEED);
    let mut roads = Shared::default();
    for (i, square) in ways.unwrap().sidecar.squares.iter().enumerate() {
        let (x, y) = (i % 640, i / 640);
        let paved = matches!(square.feature, Feature::Road | Feature::Ruts);
        let drawn = relief.class_at(x, y).is_some();
        roads.add(paved, drawn);
        let painted = |x, y| relief.paint([100, 120, 60], x, y) != [100, 120, 60];
        let beside = painted(x + 1, y) || x > 0 && painted(x - 1, y);
        assert!(!(drawn || beside) || relief.verge(x, y), "{x},{y}");
    }
    roads.check(3_000, 97);
}

/// Squares two drawings of the same thing share, and those either has.
#[derive(Debug, Default)]
struct Shared(u32, u32);

impl Shared {
    fn add(&mut self, one: bool, other: bool) {
        self.0 += u32::from(one && other);
        self.1 += u32::from(one || other);
    }

    fn check(&self, least: u32, percent: u32) {
        assert!(
            self.1 > least && self.0 * 100 >= self.1 * percent,
            "{self:?}"
        );
    }
}

/// Classes fade out one after the other as pixels grow.
#[test]
fn road_images() {
    let small = [(12.0, 100), (30.0, 60), (70.0, 24)];
    let cases = [(SQUARE_M, 640), (6.0, 200), small[0], small[1], small[2]];
    let cases = cases.map(|(pixel_m, side)| {
        let roads = raster((0, 0), side, pixel_m);
        let at = (0..side).flat_map(|y| (0..side).map(move |x| (x, y)));
        let rgb = at.flat_map(|(x, y)| roads.paint([100, 120, 60], x, y));
        (format!("{pixel_m} m"), rgb.collect())
    });
    golden::check("roads", cases);
}

/// Roads, buildings and field walls of whole composed cells: a village, a
/// highway, a road and a track between places, and farmland.
#[test]
fn land_is_the_battle_maps() {
    let Settled {
        overlays,
        land,
        relief,
    } = settled();
    let blocks = Pipeline::new(Box::new(land.people().src.clone()), 32);
    let dir = crate::society::world::workspace().join("assets/tactical/placeholder");
    let library = Library::load(&dir).unwrap();
    let ext = |cell: &RulesCell, key: &str| cell.ext.as_ref()?.get(key).cloned();
    let [mut roads, mut houses, mut walls] = [(); 3].map(|()| Shared::default());
    for cell in [(509, 867), (458, 1_081), (566, 720), (557, 930), (590, 893)] {
        let at @ (gsx, gsy) = corner(cell);
        let map = blocks.window((gsx, gsy, 64, 64), &library, Some(&**overlays));
        let map = map.unwrap();
        let relief = LandWindow::gather(relief, land, &PYRAMID, 9, at, (64, 64)).unwrap();
        for (i, rule) in map.rules.squares.iter().enumerate() {
            let (x, y) = (i % 64, i / 64);
            let paved = ext(rule, "feature").is_some_and(|f| f == "road" || f == "ruts");
            roads.add(paved, relief.road_at(x, y).is_some());
            let house = ext(rule, "building").is_some();
            houses.add(house, relief.building_at(x, y));
        }
        for beside in map.layout.walls.iter().filter_map(|wall| sides(wall, 64)) {
            let [a, b] = beside.map(|i| ext(&map.rules.squares[i], "field"));
            if a.is_some() && b.is_some() && a != b {
                let line = beside.iter().any(|i| relief.boundary_at(i % 64, i / 64));
                walls.add(true, line);
            }
        }
    }
    roads.check(300, 85);
    houses.check(300, 95);
    walls.check(60, 95);
}
