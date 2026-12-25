//! Refined 64 × 64 blocks of synthetic and stored worlds (logic/09).
#![allow(clippy::unwrap_used, clippy::cast_precision_loss)]

#[path = "../../../../tests/support/gate.rs"]
mod gate;
#[path = "../../../../tests/support/golden.rs"]
mod golden;
#[path = "../../../../tests/support/temp.rs"]
mod temp;
#[path = "../../../../tests/support/world.rs"]
mod world;

mod ground;
mod pinned;
mod rivers;
mod seams;
mod stored;
mod tiles;

use std::sync::OnceLock;
use tektomancer::{Cell, Cover, ShoreClass, TerrainKind};
use tektomancer_core::biome::Frame;
use tektomancer_core::water::PanKind;
use tektomancer_core::{HeightMm, RainfallMm, TempCentiC};
use tektomancer_refine::source::LakeInfo;
use tektomancer_refine::{refine, synthetic, Block, CellKey, GridSource, Source};

/// Cells along a side of the worlds [`land`] builds.
const SIDE: i64 = 9;
const MID: CellKey = CellKey::new(4, 4);

/// Column and row of every cell of a `side × side` world.
fn cells(side: i64) -> impl Iterator<Item = (i64, i64)> {
    (0..side * side).map(move |i| (i % side, i / side))
}

fn land(f: impl Fn(i64, i64, &mut Cell)) -> GridSource {
    seeded(42, f)
}

/// A world of level, mild grassland at 80 m, changed cell by cell by `f`;
/// it has no fine terrain.
fn seeded(seed: u64, f: impl Fn(i64, i64, &mut Cell)) -> GridSource {
    let plain = Cell {
        height: HeightMm::new(80_000),
        terrain: TerrainKind::Land,
        cover: Cover::Grass,
        slope_milli_deg: 1_000,
        temperature: TempCentiC::new(1_000),
        rainfall: RainfallMm::new(900),
        moisture: 120,
        wetness: 30,
        height_above_river_dm: 60,
        ..Cell::default()
    };
    let mut src = GridSource::new(seed, 9, 9, plain);
    for (x, y) in cells(SIDE) {
        f(x, y, src.cell_mut(CellKey::new(x, y)).unwrap());
    }
    src
}

/// The same world as recipe 9 draws it: seasonal, so with the square-scale
/// corrections.
fn recipe9(mut src: GridSource) -> GridSource {
    let rows = u32::try_from(src.cells_wide_high().1).unwrap();
    src.set_frame(Frame::new(35, 55, rows).with_seasons(true));
    src
}

/// Heights falling eastward by `drop_m` metres a cell, at `centi` hundredths
/// of a degree.
fn hillside(c: &mut Cell, x: i64, drop_m: i64, centi: i16) {
    c.height = HeightMm::new(i32::try_from(1_500_000 - 1_000 * drop_m * x).unwrap());
    c.temperature = TempCentiC::new(centi);
}

fn forest(c: &mut Cell, density: u8) {
    (c.cover, c.forest_density) = (Cover::Forest, density);
}

/// The synthetic world with frost in the west, warmth in the east, desert in
/// the north, rain in the south, and every cover somewhere on its plains.
fn climates() -> GridSource {
    let mut src = synthetic::world(7);
    for (x, y) in cells(16) {
        let c = src.cell_mut(CellKey::new(x, y)).unwrap();
        let (col, row) = (i16::try_from(x).unwrap(), u16::try_from(y).unwrap());
        c.temperature = TempCentiC::new(180 * col - 900);
        c.rainfall = RainfallMm::new(90 * row + 60);
        c.moisture = u8::try_from(16 * y).unwrap();
        let level = c.cover == Cover::Grass && c.watercourse_order == 0;
        match (x + 2 * y) % 7 {
            0 if level => c.cover = Cover::Scrub,
            1 if level => c.cover = Cover::Ice,
            2 if level => c.cover = Cover::Bare,
            3 => c.road = tektomancer::RoadClass::Track,
            4 => c.wetness = 235,
            5 => c.built_by = 1,
            _ => {}
        }
    }
    src
}

/// Sea east of column 5, behind a shore of another class in every row.
fn coast() -> GridSource {
    let mut src = land(|x, _, c| {
        if x >= 5 {
            (c.terrain, c.cover) = (TerrainKind::Sea, Cover::Bare);
        }
        let height = [9_000, 7_000, 5_000, 2_500, 800];
        let column = usize::try_from(x).unwrap();
        c.height = HeightMm::new(*height.get(column).unwrap_or(&-6_000));
        forest(c, if x < 5 { 160 } else { 0 });
    });
    let classes = [
        ShoreClass::SandBeach,
        ShoreClass::ShingleBeach,
        ShoreClass::Cliff,
        ShoreClass::RockyShore,
        ShoreClass::Marsh,
        ShoreClass::TidalFlat,
        ShoreClass::Estuary,
        ShoreClass::None,
        ShoreClass::SandBeach,
    ];
    for (y, class) in (0..).zip(classes) {
        src.set_shore(CellKey::new(4, y), class);
    }
    src
}

/// Steep ground of every cover, colder to the south.
fn mountains() -> GridSource {
    land(|x, y, c| {
        hillside(c, x, 40 + 12 * y, i16::try_from(700 - 170 * y).unwrap());
        c.slope_milli_deg = u16::try_from(24_000 + 3_000 * y).unwrap();
        match x % 4 {
            0 => forest(c, 210),
            1 => c.cover = Cover::Rock,
            2 => c.cover = Cover::Scrub,
            _ => {}
        }
    })
}

/// A salt pan with a mudflat margin, and two lakes: one with its record and
/// one of cells alone.
fn playa() -> GridSource {
    let mut src = land(|x, y, c| {
        c.rainfall = RainfallMm::new(200);
        if (x, y) == (6, 6) {
            c.terrain = TerrainKind::Lake;
        }
    });
    for (x, y) in (3..6).flat_map(|y| (2..5).map(move |x| (x, y))) {
        let kind = [PanKind::SaltCrust, PanKind::Mudflat][usize::from(x == 4)];
        src.set_pan(CellKey::new(x, y), kind);
    }
    let lake = LakeInfo {
        surface_mm: 80_000,
        depth_mm: 1_200,
    };
    src.set_lake(CellKey::new(6, 3), lake);
    src
}

/// A world with some of its blocks.
struct Sample {
    name: &'static str,
    src: GridSource,
    blocks: Vec<Block>,
}

impl Sample {
    /// Refines the cells of some patches, each `x, y, width, height`.
    fn new(name: &'static str, src: GridSource, patches: &[[i64; 4]]) -> Self {
        let patch = |&[x, y, w, h]: &[i64; 4]| {
            let cells = (0..w * h).map(move |i| CellKey::new(x + i % w, y + i / w));
            cells.collect::<Vec<_>>()
        };
        let blocks = std::thread::scope(|threads| {
            let cells = patches.iter().flat_map(patch);
            let src = &src;
            let blocks = cells.map(|c| threads.spawn(move || refine(src, c).unwrap()));
            let blocks: Vec<_> = blocks.collect();
            blocks.into_iter().map(|b| b.join().unwrap()).collect()
        });
        Self { name, src, blocks }
    }

    fn block(&self, x: i64, y: i64) -> &Block {
        let cell = CellKey::new(x, y);
        self.blocks.iter().find(|b| b.cell == cell).unwrap()
    }
}

/// The worlds the pins and the rules of every block read. Neighbouring cells
/// are sampled together, so their seams can be compared.
fn samples() -> &'static [Sample] {
    static SAMPLES: OnceLock<Vec<Sample>> = OnceLock::new();
    SAMPLES.get_or_init(|| {
        let mut southern = climates();
        southern.set_frame(Frame::new(-55, -35, 16).with_seasons(true));
        // Only the northernmost shore has a class.
        let mut unclassed = coast();
        for y in 1..SIDE {
            unclassed.set_shore(CellKey::new(4, y), ShoreClass::None);
        }
        // Forest, lake, tributary, coast, hill, marsh, sea and world edges.
        let features = [
            [1, 1, 3, 3],
            [10, 2, 3, 2],
            [9, 6, 2, 2],
            [5, 12, 2, 2],
            [2, 10, 2, 2],
            [8, 9, 2, 2],
            [5, 14, 1, 1],
            [0, 7, 1, 1],
            [15, 7, 1, 1],
            [15, 15, 1, 1],
        ];
        let sparse: Vec<_> = (0..16).map(|i| [i, (7 * i + 2) % 13, 1, 1]).collect();
        let lakes = [[4, 3, 2, 3], [6, 3, 1, 1], [6, 6, 1, 1]];
        let of = Sample::new;
        vec![
            of("synthetic", synthetic::world(42), &features),
            of("climates", recipe9(climates()), &sparse),
            of("climates, recipe 8", climates(), &sparse),
            of("climates, south", southern, &sparse[2..8]),
            of("coast", recipe9(coast()), &[[3, 0, 2, 9]]),
            of("coast, recipe 8", coast(), &[[3, 0, 2, 4]]),
            of("coast, no class", unclassed, &[[3, 6, 2, 2]]),
            of("mountains", recipe9(mountains()), &[[3, 1, 3, 7]]),
            of("mountains, recipe 8", mountains(), &[[4, 1, 2, 6]]),
            of("playa", playa(), &lakes),
            of("river", rivers::diagonal(), &[[2, 3, 4, 2]]),
            of("river, recipe 9", rivers::formed(), &[[2, 3, 4, 2]]),
            of("gorge", rivers::gorge(), &[[3, 3, 2, 2]]),
        ]
    })
}

/// Share of a block's squares with one of these grounds.
fn share(b: &Block, grounds: &[&str]) -> f64 {
    let found = b.ground.iter().filter(|g| grounds.contains(g)).count();
    found as f64 / b.ground.len() as f64
}
