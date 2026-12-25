//! Natural caves: cellular-automaton caverns, joined by tunnels, with a
//! mouth, water, loose ground and cave dressing.

mod carve;

use crate::dress::{item, Dresser, Item, Side, SIDES};
use crate::grid::{self, steps_from, Grid, N4, ROCK};
use crate::rng::Rng;
use crate::{Dungeon, DungeonError, Exit, ExitKind, Params, Purpose, Room, CAVE_KIT, ROCK_GROUND};
use std::cmp::Reverse;
use std::collections::BTreeMap;
use tektomancer_tactical::layout::{LightSource, Square, TAG_NATURAL};
use tektomancer_tactical::noise::fbm;
use tektomancer_tactical::TacticalLayout;

const STALAGMITE: Item = item("veg.stalagmite", 1, 1, true);
const BOULDER: Item = item("veg.boulder", 1, 1, true);
const ROCK_SMALL: Item = item("veg.rock_small", 1, 1, true);
const ROCK_LARGE: Item = item("veg.rock_large", 2, 2, true);
const STONES: Item = item("veg.stones", 1, 1, true);
const RUBBLE: Item = item("prop.rubble_pile", 1, 1, false);
const MUSHROOMS: Item = item("veg.mushroom_ring", 1, 1, false);
const BONES: Item = item("prop.bone_pile", 1, 1, false);
const SKELETON: Item = item("prop.skeleton", 1, 2, false);
const TREASURE: Item = item("prop.chest_treasure", 1, 1, false);
const STAIRS_DOWN: Item = item("prop.stairs_down", 1, 2, false);

/// Steps over floor from `start` to every square.
fn walk(g: &Grid, start: (u32, u32)) -> Vec<u32> {
    steps_from((g.w, g.h), [start], |x, y| g.at(x, y) != ROCK)
}

/// Distance from every square to the nearest rock (rock itself is 0).
fn rock_distance(g: &Grid) -> Vec<u32> {
    let rock = g.squares().filter(|&(x, y)| g.at(x, y) == ROCK);
    steps_from((g.w, g.h), rock, |_, _| true)
}

/// The shortest floor path between two squares.
fn path(g: &Grid, a: (u32, u32), b: (u32, u32)) -> Vec<(u32, u32)> {
    let d = walk(g, b);
    let mut out = vec![a];
    let mut at = a;
    while at != b {
        let here = d[g.idx(at.0, at.1)];
        if here == u32::MAX || here == 0 {
            break;
        }
        let mut next = None;
        for (dx, dy) in N4 {
            let (nx, ny) = (i64::from(at.0) + dx, i64::from(at.1) + dy);
            if !g.floor(nx, ny) {
                continue;
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let n = (nx as u32, ny as u32);
            if d[g.idx(n.0, n.1)] + 1 == here {
                next = Some(n);
                break;
            }
        }
        let Some(n) = next else { break };
        out.push(n);
        at = n;
    }
    out
}

/// A carved cave and what its water, ground and dressing read.
struct Cave {
    g: Grid,
    /// The seed of the noise fields.
    salt: u64,
    /// Floor squares, row-major.
    floor: Vec<(u32, u32)>,
    /// Steps from the nearest rock.
    near_rock: Vec<u32>,
    /// Steps over floor from the mouth.
    from_mouth: Vec<u32>,
    /// Water depth, feet.
    depth: Vec<u8>,
}

impl Cave {
    /// Whether the map square `(x, y)` is floor.
    fn is_floor(&self, x: u32, y: u32) -> bool {
        self.g.zone[self.g.idx(x, y)] != ROCK
    }

    #[allow(clippy::cast_precision_loss)] // map sides are at most 160
    fn noise(&self, k: u64, x: u32, y: u32, scale: f32) -> f32 {
        fbm(self.salt ^ k, x as f32 / scale, y as f32 / scale, 3, None)
    }

    /// Whether a square beside `(x, y)` holds water.
    fn beside_water(&self, x: u32, y: u32) -> bool {
        N4.iter().any(|(dx, dy)| {
            let (x, y) = (i64::from(x) + dx, i64::from(y) + dy);
            self.g.floor(x, y)
                && self.depth[usize::try_from(y * i64::from(self.g.w) + x).unwrap_or(0)] > 0
        })
    }

    /// Pools in open ground away from the mouth, and often a stream.
    fn add_water(&mut self, rng: &mut Rng) {
        for &(x, y) in &self.floor {
            let i = self.g.idx(x, y);
            if self.from_mouth[i] < 6 {
                continue;
            }
            let v = self.noise(1, x, y, 7.0);
            if self.near_rock[i] >= 2 && v > 0.67 {
                self.depth[i] = if v > 0.73 && self.near_rock[i] >= 3 {
                    6
                } else {
                    2
                };
            }
        }
        if !rng.chance(0.8) || self.floor.len() <= 60 {
            return;
        }
        // The stream runs between two squares about as far apart as any.
        let farthest = |from: (u32, u32)| {
            let d = walk(&self.g, from);
            self.floor
                .iter()
                .map(|&(x, y)| (d[self.g.idx(x, y)], x, y))
                .filter(|&(d, _, _)| d != u32::MAX)
                .max()
                .map(|(_, x, y)| (x, y))
        };
        let any = self.floor[rng.index(self.floor.len())];
        let ends = farthest(any).and_then(|a| Some((a, farthest(a)?)));
        for (x, y) in ends.map_or_else(Vec::new, |(a, b)| path(&self.g, a, b)) {
            let i = self.g.idx(x, y);
            if self.from_mouth[i] >= 3 && self.depth[i] == 0 {
                self.depth[i] = 1 + u8::from(rng.chance(0.3));
            }
        }
    }

    /// The ground key of a floor square; `scree` is difficult terrain.
    fn ground(&self, x: u32, y: u32) -> &'static str {
        let i = self.g.idx(x, y);
        if self.depth[i] > 0 {
            "gravel"
        } else if self.beside_water(x, y) {
            if self.noise(2, x, y, 3.0) > 0.5 {
                "mud"
            } else {
                "gravel"
            }
        } else if self.noise(3, x, y, 6.0) > 0.66 && self.near_rock[i] <= 2 {
            "scree"
        } else if self.noise(4, x, y, 5.0) > 0.72 {
            "moss"
        } else {
            "cave_floor"
        }
    }

    /// Sets the stairs down in the farthest dry wall slot from the mouth.
    fn descent(&self, d: &mut Dresser) -> Option<Exit> {
        let g = &self.g;
        let region = |x: u32, y: u32| self.is_floor(x, y);
        let mut by_far: Vec<(u32, u32)> = self
            .floor
            .iter()
            .copied()
            .filter(|&(x, y)| self.from_mouth[g.idx(x, y)] != u32::MAX)
            .collect();
        by_far.sort_by_key(|&(x, y)| (Reverse(self.from_mouth[g.idx(x, y)]), y, x));
        for (x, y) in by_far {
            for side in SIDES {
                // The stair's back against rock, its foot on dry floor.
                let (at, back, foot) = match side {
                    Side::N => ((x, y), (x, y.wrapping_sub(1)), (x, y + 2)),
                    Side::S => ((x, y.wrapping_sub(1)), (x, y + 1), (x, y.wrapping_sub(2))),
                    Side::W => ((x, y), (x.wrapping_sub(1), y), (x + 2, y)),
                    Side::E => ((x.wrapping_sub(1), y), (x + 1, y), (x.wrapping_sub(2), y)),
                };
                let in_map = |(a, b): (u32, u32)| a < g.w && b < g.h;
                if !in_map(back) || !in_map(foot) || self.is_floor(back.0, back.1) {
                    continue;
                }
                if !self.is_floor(foot.0, foot.1) || d.is_used(foot.0, foot.1) {
                    continue;
                }
                if d.place(&STAIRS_DOWN, at, side.rotation(), &region) {
                    d.keep(foot.0, foot.1);
                    return Some(Exit {
                        kind: ExitKind::StairsDown,
                        x: foot.0,
                        y: foot.1,
                    });
                }
            }
        }
        None
    }

    /// Up to `count` of `it` on random dry squares where `ok` holds; where
    /// they stand.
    fn scatter(
        &self,
        rng: &mut Rng,
        d: &mut Dresser,
        (it, count): (&Item, usize),
        ok: &dyn Fn(u32, u32) -> bool,
    ) -> Vec<(u32, u32)> {
        let spots: Vec<(u32, u32)> = self
            .floor
            .iter()
            .copied()
            .filter(|&(x, y)| self.depth[self.g.idx(x, y)] == 0 && ok(x, y))
            .collect();
        let mut placed = Vec::new();
        if spots.is_empty() {
            return placed;
        }
        let region = |x: u32, y: u32| self.is_floor(x, y);
        for _ in 0..count * 4 {
            if placed.len() >= count {
                break;
            }
            let at = spots[rng.index(spots.len())];
            let rot = rng.quarter_turn();
            if d.place(it, at, rot, &region) {
                placed.push(at);
            }
        }
        placed
    }

    /// Rocks, rubble, fungus and the leftovers of a lair; where the fungus
    /// grows.
    fn dress(&self, rng: &mut Rng, d: &mut Dresser) -> Vec<(u32, u32)> {
        let rock_at = |x: u32, y: u32| self.near_rock[self.g.idx(x, y)];
        let open_floor = |x: u32, y: u32| rock_at(x, y) >= 2;
        let by_wall = |x: u32, y: u32| rock_at(x, y) == 1;
        let damp = |x: u32, y: u32| self.ground(x, y) == "moss" || self.beside_water(x, y);
        let n = self.floor.len();
        self.scatter(rng, d, (&STALAGMITE, n / 45 + 1), &open_floor);
        self.scatter(rng, d, (&ROCK_LARGE, n / 260), &open_floor);
        self.scatter(rng, d, (&BOULDER, n / 90), &by_wall);
        self.scatter(rng, d, (&ROCK_SMALL, n / 90), &by_wall);
        self.scatter(rng, d, (&STONES, n / 120), &by_wall);
        self.scatter(rng, d, (&RUBBLE, n / 70 + 1), &|_, _| true);
        let fungus = self.scatter(rng, d, (&MUSHROOMS, n / 80 + 1), &damp);
        // Lair leftovers in a quiet corner.
        let bones = 1 + rng.index(3);
        self.scatter(rng, d, (&BONES, bones), &by_wall);
        if rng.chance(0.5) {
            self.scatter(rng, d, (&SKELETON, 1), &by_wall);
        }
        if rng.chance(0.4) {
            self.scatter(rng, d, (&TREASURE, 1), &by_wall);
        }
        fungus
    }

    /// The one cavern "room": the bounding box of the floor.
    fn room(&self) -> Room {
        let xs = || self.floor.iter().map(|&(x, _)| x);
        let ys = || self.floor.iter().map(|&(_, y)| y);
        let span = |lo: Option<u32>, hi: Option<u32>, max: u32| {
            let (lo, hi) = (lo.unwrap_or(max), hi.unwrap_or(0));
            (lo, hi.saturating_sub(lo) + 1)
        };
        let (x, w) = span(xs().min(), xs().max(), self.g.w);
        let (y, h) = span(ys().min(), ys().max(), self.g.h);
        Room {
            id: 0,
            purpose: Purpose::Cavern,
            x,
            y,
            w,
            h,
        }
    }
}

pub(crate) fn generate(p: &Params) -> Result<Dungeon, DungeonError> {
    let (w, h) = (p.width, p.height);
    let mut rng = Rng::new(p.seed ^ 0xCA7E);
    let mut g = (0..16)
        .find_map(|_| carve::caverns(&mut rng, w, h))
        .ok_or_else(|| DungeonError::Generation(format!("no usable cavern on a {w}x{h} map")))?;
    let (open, mouth) = carve::mouth(&mut rng, &mut g);
    let mut cave = Cave {
        salt: p.seed ^ 0x57A1,
        floor: g.squares().filter(|&(x, y)| g.at(x, y) != ROCK).collect(),
        near_rock: rock_distance(&g),
        from_mouth: walk(&g, mouth),
        depth: vec![0; g.zone.len()],
        g,
    };
    cave.add_water(&mut rng);
    let g = &cave.g;

    let mut layout = TacticalLayout::new(&format!("cave_{}", p.seed), w, h, ROCK_GROUND);
    let mut difficult = vec![false; g.zone.len()];
    for &(x, y) in &cave.floor {
        let i = g.idx(x, y);
        let ground = cave.ground(x, y);
        difficult[i] = ground == "scree";
        if let Some(sq) = layout.square_mut(x, y) {
            *sq = Square {
                ground: ground.into(),
                elevation_ft: 0,
                water_depth_ft: cave.depth[i],
                dryness: 0,
            };
        }
    }
    layout.walls = grid::walls(g, &BTreeMap::new(), &open, CAVE_KIT);
    // Every cave wall is a rock face: drawn as a smoothed outline (OI-38).
    for w in &mut layout.walls {
        w.tags.push(TAG_NATURAL.to_string());
    }

    let mut d = Dresser::new(w, h);
    d.wet = cave.depth.iter().map(|&v| v > 0).collect();
    for (x, y) in g.squares() {
        if cave.from_mouth[g.idx(x, y)] <= 2 {
            d.keep(x, y);
        }
    }
    let descent = cave
        .descent(&mut d)
        .ok_or_else(|| DungeonError::Generation("no slot for the descent".into()))?;
    let fungus = cave.dress(&mut rng, &mut d);
    layout.placements = d.placements;
    // Faintly glowing fungus: the only light down here.
    #[allow(clippy::cast_precision_loss)] // map sides are at most 160
    layout
        .lights
        .extend(fungus.iter().step_by(2).map(|&(x, y)| LightSource {
            x: x as f32 + 0.5,
            y: y as f32 + 0.5,
            radius_ft: 10,
            colour: [120, 220, 200],
        }));
    let mouth = Exit {
        kind: ExitKind::Mouth,
        x: mouth.0,
        y: mouth.1,
    };
    Ok(Dungeon {
        params: *p,
        rules: grid::rules(g, &difficult),
        layout,
        rooms: vec![cave.room()],
        doors: Vec::new(),
        exits: vec![mouth, descent],
    })
}
