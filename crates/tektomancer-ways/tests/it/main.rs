//! Tactical roads and crossings (logic/11).
#![allow(
    clippy::unwrap_used,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

#[path = "../../../../tests/support/golden.rs"]
mod golden;
mod pinned;
mod rules;
mod seams;

use tektomancer_tactical::TacticalLayout;
use tektomancer_ways::{
    apply_ways, Crossing, CrossingKind, RiverChannel, Road, RoadClass, Terrain, WaysOutput,
    SQUARE_M,
};

/// The ground under a scene; squares are global.
#[derive(Clone)]
struct Ground {
    height: fn(f64, f64) -> f64,
    channels: Vec<RiverChannel>,
    /// River water the caller rasterises itself.
    raster: Option<fn(i64, i64) -> bool>,
    /// Open water the caller knows everywhere.
    open: Option<fn(i64, i64) -> bool>,
    wet: bool,
}

impl Terrain for Ground {
    fn height_m(&self, x: f64, y: f64) -> f64 {
        (self.height)(x, y)
    }
    fn channels(&self) -> &[RiverChannel] {
        &self.channels
    }
    fn rivers_rasterised(&self) -> bool {
        self.raster.is_some()
    }
    fn river_water(&self, gx: i64, gy: i64) -> bool {
        self.raster.is_some_and(|f| f(gx, gy))
    }
    fn open_water(&self, gx: i64, gy: i64) -> Option<bool> {
        self.open.map(|f| f(gx, gy))
    }
    fn wet_ground(&self, _: i64, _: i64) -> bool {
        self.wet
    }
}

/// Ways, ground and the depth of the water the window already holds.
#[derive(Clone)]
struct Scene {
    roads: Vec<Road>,
    crossings: Vec<Crossing>,
    ground: Ground,
    standing: fn(i64, i64) -> u8,
}

impl Scene {
    fn new(roads: Vec<Road>) -> Self {
        let ground = Ground {
            height: flat,
            channels: Vec::new(),
            raster: None,
            open: None,
            wet: false,
        };
        Self {
            roads,
            crossings: Vec::new(),
            ground,
            standing: |_, _| 0,
        }
    }

    fn river(mut self, x: f64, width_m: f64, depth_m: f64) -> Self {
        // A north-south river with a gentle meander.
        let at = |k: i32| {
            let y = f64::from(k) * 20.0;
            [x + 2.0 * (y / 45.0).sin(), y]
        };
        let centreline = (-10..=20).map(at).collect();
        self.ground.channels.push(RiverChannel {
            id: 1,
            centreline,
            width_m,
            depth_m,
        });
        self
    }

    fn crossing(mut self, kind: CrossingKind, at: [i64; 2], width_m: u32) -> Self {
        let road_class = self.roads[0].class;
        self.crossings.push(Crossing {
            id: 1 + self.crossings.len() as u64,
            kind,
            water: "river".into(),
            x_m: at[0],
            y_m: at[1],
            width_m,
            order: 3,
            road_class,
            river: String::new(),
        });
        self
    }

    /// The `w` x `h` window whose north-west square is `(gx, gy)`.
    fn draw(&self, (gx, gy): (i64, i64), w: u32, h: u32) -> (TacticalLayout, WaysOutput) {
        let mut l = TacticalLayout::new("test", w, h, "grass");
        for y in 0..h {
            for x in 0..w {
                let depth = (self.standing)(gx + i64::from(x), gy + i64::from(y));
                if depth > 0 {
                    let sq = l.square_mut(x, y).unwrap();
                    (sq.water_depth_ft, sq.ground) = (depth, "water_deep".into());
                }
            }
        }
        let origin = [gx as f64 * SQUARE_M, gy as f64 * SQUARE_M];
        let out = apply_ways(
            &mut l,
            origin,
            &self.roads,
            &self.crossings,
            &self.ground,
            7,
        )
        .unwrap();
        (l, out)
    }
}

fn road(id: u64, class: RoadClass, wealth: u8, points: &[[i64; 2]]) -> Road {
    Road {
        id,
        class,
        segments: vec![points.to_vec()],
        wealth,
    }
}

fn flat(x: f64, y: f64) -> f64 {
    10.0 + 0.004 * x + 0.3 * (x / 21.0).sin() * (y / 17.0).cos()
}

fn slope(x: f64, y: f64) -> f64 {
    300.0 - 0.25 * y + 0.03 * x
}

/// A highway bridged over a 20 m river, with a track joining it.
fn bridge() -> Scene {
    let highway = [[-1000, 52], [0, 40], [100, 34], [1100, 24]];
    Scene::new(vec![
        road(1, RoadClass::Highway, 170, &highway),
        road(2, RoadClass::Track, 90, &[[80, 35], [86, -40], [90, -300]]),
    ])
    .river(50.0, 20.0, 2.8)
    .crossing(CrossingKind::Bridge, [50, 37], 20)
}

/// A road straight up a 25 % slope.
fn climb() -> Scene {
    let up = [[40, -300], [40, -100], [40, 100], [40, 300]];
    let mut s = Scene::new(vec![road(6, RoadClass::Road, 90, &up)]);
    s.ground.height = slope;
    s
}

fn ferry() -> Scene {
    let line = [[-400, 30], [0, 36], [100, 38], [400, 34]];
    Scene::new(vec![road(5, RoadClass::Road, 110, &line)])
        .river(50.0, 40.0, 4.0)
        .crossing(CrossingKind::Ferry, [50, 37], 40)
}

fn ford() -> Scene {
    let line = [[40, -300], [42, 0], [44, 300]];
    let mut s = Scene::new(vec![road(3, RoadClass::Track, 60, &line)]).crossing(
        CrossingKind::Ford,
        [42, 40],
        12,
    );
    let centreline = vec![[-200.0, 40.0], [0.0, 41.0], [100.0, 39.0], [300.0, 40.0]];
    let river = RiverChannel {
        id: 2,
        centreline,
        width_m: 12.0,
        depth_m: 1.3,
    };
    s.ground.channels.push(river);
    s
}

/// A meandering east-west river in the caller's raster, 10 m across.
fn raster_river(gx: i64, gy: i64) -> bool {
    let (x, y) = ((gx as f64 + 0.5) * SQUARE_M, (gy as f64 + 0.5) * SQUARE_M);
    (y - 100.0 - 15.0 * (x / 40.0).sin()).abs() <= 5.0
}

/// A road bridged by a record 30 m off that river, and a track that meets
/// it where no record is.
fn wet() -> Scene {
    let mut s = Scene::new(vec![
        road(
            1,
            RoadClass::Road,
            100,
            &[[40, -300], [42, 0], [45, 200], [50, 500]],
        ),
        road(
            2,
            RoadClass::Track,
            90,
            &[[150, -300], [155, 100], [160, 500]],
        ),
    ])
    .crossing(CrossingKind::Bridge, [42, 80], 10);
    let centreline = (-40..=80)
        .map(|k| {
            let x = f64::from(k) * 5.0;
            [x, 100.0 + 15.0 * (x / 40.0).sin()]
        })
        .collect();
    s.ground.channels.push(RiverChannel {
        id: 1,
        centreline,
        width_m: 10.0,
        depth_m: 1.5,
    });
    s.ground.raster = Some(raster_river);
    s
}

/// Narrow channels every 20 m across a highway.
fn braids() -> Scene {
    let line = [[-600, 50], [1000, 50]];
    let mut s = Scene::new(vec![road(1, RoadClass::Highway, 170, &line)]);
    s.ground.raster = Some(|gx, _| (0..256).contains(&gx) && gx.rem_euclid(13) < 3);
    s
}

/// A rasterised river 250 m wide.
fn wide_river() -> Scene {
    let mut s = Scene::new(vec![road(
        2,
        RoadClass::Highway,
        170,
        &[[-500, 50], [900, 50]],
    )]);
    s.ground.raster = Some(|gx, _| (64..224).contains(&gx));
    s
}

/// A sea ferry: a 300 m strait, or a 938 m sound too wide to rope.
fn sea(sound: bool) -> Scene {
    let mut s = Scene::new(vec![road(
        1,
        RoadClass::Road,
        90,
        &[[-500, 50], [1600, 50]],
    )])
    .crossing(CrossingKind::Ferry, [if sound { 600 } else { 250 }, 50], 0);
    s.crossings[0].water = "sea".into();
    let water: fn(i64, i64) -> bool = if sound {
        |gx, _| (64..664).contains(&gx)
    } else {
        |gx, _| (64..256).contains(&gx)
    };
    s.ground.open = Some(water);
    s.standing = if sound {
        |gx, _| 12 * u8::from((64..664).contains(&gx))
    } else {
        |gx, _| 12 * u8::from((64..256).contains(&gx))
    };
    s
}

/// A highway or a lake ferry over a round lake of radius 10 squares.
fn lake(ferried: bool) -> Scene {
    let mut s = Scene::new(vec![road(
        1,
        RoadClass::Highway,
        170,
        &[[-500, 50], [600, 50]],
    )]);
    if ferried {
        s = s.crossing(CrossingKind::Ferry, [50, 50], 0);
        s.crossings[0].water = "lake".into();
    }
    s.standing = |x, y| 8 * u8::from((x - 32).pow(2) + (y - 32).pow(2) <= 100);
    s
}
