//! A synthetic world of two by two areas. Ranges with snow, lowlands and seas
//! cross every seam, a lake covers the middle corner, a dried basin with a
//! salt lake lies below the sea, and a river with a tributary runs through
//! three of the areas.

use super::{edge, global, lake, river as river_cell, spring, SIDES};
use crate::*;
use std::sync::OnceLock;
use tektomancer_core::hydrology::{channel_width_dm, ChannelEdge};
use tektomancer_core::{biome::Frame, AreaCells, AreaCoord, AreaObjects, Cell, CellCoord};
use tektomancer_core::{DischargeMilli, HeightMm, ShoreClass, ShoreLayer, TempCentiC};
use tektomancer_core::{TerrainField, TerrainKind, TerrainPoint};

const fn at(x: i32, y: i32) -> AreaCoord {
    AreaCoord::new(x, y)
}
pub const AREAS: [AreaCoord; 4] = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
const AREA_UM: i64 = 51_200_000_000;

/// Node spacing of the canonical field, and wider ones for small images. A
/// recipe before 5 must meet every cell.
pub const FINE_UM: i64 = 39_062_500;
pub const fn wide_um(recipe: u16) -> i64 {
    if recipe < 5 {
        100_000_000
    } else {
        312_500_000
    }
}

/// A triangle wave between `-high` and `high`.
const fn wave(at: i64, period: i64, high: i64) -> i64 {
    (at.rem_euclid(period) * 4 * high / period - 2 * high).abs() - high
}

/// Height in millimetres at a place in metres from the centre of cell 0,0.
pub fn height(x: i64, y: i64) -> i32 {
    let high = 120_000 + wave(y, 37_000, 3_500_000).max(0);
    let range = wave(x + y / 3, 41_000, high) + high / 4;
    let ridges = wave(2 * y - x, 5_000, range.max(0) / 10);
    i32::try_from(range + ridges + wave(x + y, 430, high / 100)).unwrap()
}

/// Whether a cell lies in a circle.
fn within((x, y): (i64, i64), (cx, cy, radius): (i64, i64, i64)) -> bool {
    (x - cx).pow(2) + (y - cy).pow(2) < radius * radius
}

/// The lakes, one fresh and one salt, with their surfaces, and the dried
/// basin around the salt one.
const LAKES: [((i64, i64, i64), i32); 2] = [((512, 512, 30), 20_000), ((300, 800, 15), -300_000)];
const BASIN: (i64, i64, i64) = (300, 800, 60);

fn cell(place: (i64, i64)) -> Cell {
    let (x, y) = (place.0 * 100, place.1 * 100);
    let height = height(x, y);
    let wet = |&(shore, level): &(_, i32)| height < level && within(place, shore);
    let kind = match height {
        _ if LAKES.iter().any(wet) => TerrainKind::Lake,
        ..=0 if !within(place, BASIN) => TerrainKind::Sea,
        _ => TerrainKind::Land,
    };
    let reach = river().iter().find(|(at, _)| *at == place);
    let mut cell = river_cell(kind, height, reach.map_or(0, |reach| reach.1));
    // The northern strip has no ecology, like worlds before recipe 4. Soil is
    // even along the inner edges: from recipe 5 the shading averages moisture
    // over ten cells and an area knows one cell of its neighbour.
    let byte = |v: i64| u8::try_from(v + 128).unwrap();
    let ecology = |v: i64| byte(if place.1 < 60 { -128 } else { v });
    let inner = |v: i64| (505..519).contains(&v);
    let even = inner(place.0) || inner(place.1);
    cell.moisture = ecology(if even { 32 } else { wave(x - y, 9_000, 127) });
    cell.forest_density = ecology(wave(x + 2 * y, 7_000, 127));
    cell.wetness = byte(wave(x, 2_300, 127));
    cell.temperature = TempCentiC::new(i16::try_from(1_500 - height / 100_000 * 65).unwrap());
    cell
}

/// The place of an area's cell in the world.
fn place(area: AreaCoord, x: u16, y: u16) -> (i64, i64) {
    let global = |area: i32, v: u16| i64::from(area) * 512 + i64::from(v);
    (global(area.x, x), global(area.y, y))
}

/// The value of area `at` of a table made once.
fn of_area<T>(
    table: &'static OnceLock<[T; 4]>,
    make: impl Fn(AreaCoord) -> T,
    at: AreaCoord,
) -> &'static T {
    &table.get_or_init(|| AREAS.map(make))[usize::try_from(at.y * 2 + at.x).unwrap()]
}

/// The saved cells of an area.
pub fn cells(at: AreaCoord) -> &'static AreaCells {
    static CELLS: OnceLock<[AreaCells; 4]> = OnceLock::new();
    of_area(&CELLS, |at| super::area(|x, y| cell(place(at, x, y))), at)
}

type Reach = ((i64, i64), u64);

/// The river's cells with their discharge, which swells from 300 l/s to over
/// 200 m3/s. It leaves area 1,0 to the south, then 1,1 to the west.
fn river() -> &'static [Reach] {
    static RIVER: OnceLock<Vec<Reach>> = OnceLock::new();
    RIVER.get_or_init(|| {
        let mut out = vec![((700, 400), 300)];
        for (dx, dy, steps) in [(-1, 1, 60), (0, 1, 80), (-1, 1, 50), (-1, 0, 110)] {
            for _ in 0..steps {
                let ((x, y), discharge) = out[out.len() - 1];
                out.push(((x + dx, y + dy), discharge + discharge / 44 + 1));
            }
        }
        out
    })
}

/// The river and a tributary that joins it at 640,460.
pub fn channel_edges() -> Vec<ChannelEdge> {
    let side: Vec<Reach> = (0..=40).map(|i| ((600 + i, 420 + i), 900)).collect();
    let width = |q| channel_width_dm(DischargeMilli::new(q)).unwrap();
    let node = |(x, y)| (u32::try_from(x).unwrap(), u32::try_from(y).unwrap());
    let steps = river().windows(2).chain(side.windows(2));
    let edges = steps.map(|p| ChannelEdge {
        to_width_dm: width(p[1].1),
        ..edge(node(p[0].0), node(p[1].0), width(p[0].1), p[0].1)
    });
    edges.collect()
}

/// The river, a spring, and the lake pieces of area `at`.
pub fn objects(at: AreaCoord) -> &'static AreaObjects {
    static OBJECTS: OnceLock<[AreaObjects; 4]> = OnceLock::new();
    let make = |at| {
        let mut objects = AreaObjects::empty();
        objects.channel_edges = channel_edges();
        let spring = spring(global(200, 120), 900_000);
        objects.global.reaches.push(spring);
        for (shore, surface) in LAKES {
            let all = (0..512).flat_map(|y| (0..512).map(move |x| super::at(x, y)));
            let wet = |c: &CellCoord| cells(at).get(*c).terrain == TerrainKind::Lake;
            let held = all.filter(|c| within(place(at, c.x(), c.y()), shore) && wet(c));
            objects.lakes.push(lake(held.collect(), surface));
        }
        objects
    };
    of_area(&OBJECTS, make, at)
}

fn halo(area: AreaCoord) -> AtlasHalo {
    let mut halo = AtlasHalo::new();
    for (side, dx, dy) in SIDES {
        let near = at(area.x + dx, area.y + dy);
        if AREAS.contains(&near) {
            let lakes = &objects(near).lakes;
            halo.copy_neighbor_with_lakes(side, cells(near), lakes)
                .unwrap();
        } else {
            halo.mark_world_edge(side).unwrap();
        }
    }
    halo
}

/// Heights at the nodes `x0..=x1` and `y0..=y1` of a lattice.
fn sampled(spacing_um: i64, [x0, x1]: [i64; 2], [y0, y1]: [i64; 2]) -> TerrainField {
    let metres = |node: i64| node * spacing_um / 1_000_000;
    let nodes = (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| (x, y)));
    let heights = nodes.map(|(x, y)| HeightMm::new(height(metres(x), metres(y))));
    let [x_um, y_um] = [x0, y0].map(|node| node * spacing_um);
    let count = |n: i64| u32::try_from(n).unwrap();
    let (wide, high) = (count(x1 - x0 + 1), count(y1 - y0 + 1));
    let (origin, heights) = (TerrainPoint { x_um, y_um }, heights.collect());
    TerrainField::new(origin, count(spacing_um), wide, high, heights).unwrap()
}

/// The fine field around an area, and the extent of the world's.
pub fn window(at: AreaCoord, spacing_um: i64) -> (AtlasFineWorldBounds, TerrainField) {
    let last = (2 * AREA_UM + spacing_um - 1) / spacing_um;
    let axis = |area: i32| {
        let margin = 8 * spacing_um + 100_000_000;
        let from = i64::from(area) * AREA_UM - margin;
        let to = from + AREA_UM + 2 * margin;
        let nodes = [from.div_euclid(spacing_um), to / spacing_um + 1];
        nodes.map(|node| node.clamp(0, last))
    };
    let [min, max] = [0, last * spacing_um].map(|um| TerrainPoint { x_um: um, y_um: um });
    let field = sampled(spacing_um, axis(at.x), axis(at.y));
    (AtlasFineWorldBounds { min, max }, field)
}

/// The world on the 1 km lattice, 9 km beyond its rim.
pub fn sky() -> TerrainField {
    sampled(1_000_000_000, [-9, 112], [-9, 112])
}

/// Every class in turn along the low shores.
fn shore() -> &'static ShoreLayer {
    static SHORE: OnceLock<ShoreLayer> = OnceLock::new();
    let class = |x: i64, y: i64| match height(x * 100, y * 100) {
        -60_000..=60_000 => ShoreClass::from_u8(((x / 9 + y / 7) % 8).to_le_bytes()[0]).unwrap(),
        _ => ShoreClass::None,
    };
    SHORE.get_or_init(|| ShoreLayer {
        spacing_um: 100_000_000,
        width: 1_024,
        height: 1_024,
        classes: (0..1_024)
            .flat_map(|y| (0..1_024).map(move |x| class(x, y)))
            .collect(),
        islands: Vec::new(),
        landforms: Vec::new(),
    })
}

/// Salt lake, crust, mudflat and bare ground in the dried basin.
fn salt(x: i64, y: i64) -> u8 {
    match (x / 7 + y / 5) % 3 {
        _ if within((x, y), LAKES[1].0) => SALT_SALINE_LAKE,
        0 if within((x, y), BASIN) => SALT_CRUST,
        1 if within((x, y), BASIN) => SALT_MUDFLAT,
        _ => SALT_NONE,
    }
}

/// An area as a world of this recipe shades it; 0 has no fine terrain.
pub fn terrain(at: AreaCoord, recipe: u16, spacing_um: i64) -> AtlasTerrain {
    let (cells, lakes, halo) = (cells(at), &objects(at).lakes[..], halo(at));
    let (bounds, field) = window(at, spacing_um);
    let terrain = match recipe {
        0 => AtlasTerrain::new_with_lakes(cells, lakes, halo),
        1..=3 => AtlasTerrain::new_with_fine(cells, lakes, halo, at, bounds, field),
        4 => AtlasTerrain::new_with_fine_sky(cells, lakes, halo, at, bounds, field, sky()),
        _ => AtlasTerrain::new_with_fine_formed(cells, lakes, halo, at, bounds, field, sky()),
    };
    let frame = Frame::new(-45, 65, 1_024).with_seasons(true);
    let terrain = terrain.unwrap().with_recipe(recipe).with_frame(frame);
    match recipe {
        0..=5 => terrain,
        6 => terrain.with_shore(shore(), at),
        _ => terrain
            .with_shore(shore(), at)
            .with_salt(at, salt)
            .with_data_meanders(),
    }
}

/// The channels an overview draws in an area; a stretch of them is braided.
pub fn channels(at: AreaCoord) -> OverviewChannelContext {
    let mut context = OverviewChannelContext::new(at, 2, 2).unwrap();
    for near in AREAS {
        context.add_area(near, objects(near)).unwrap();
    }
    let braided = channel_edges().into_iter().skip(195).take(60);
    let braided = braided.map(|edge| (edge.from, 6_000));
    context.add_braided(braided).unwrap();
    context.finish().unwrap()
}
