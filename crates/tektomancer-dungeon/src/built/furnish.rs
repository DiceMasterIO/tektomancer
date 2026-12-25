//! Stairs, furniture and torches.

use super::{zone_of, Plan};
use crate::dress::{item, turned, Area, Dresser, Item, Side, SIDES};
use crate::grid::{self, Grid, Rect, CORRIDOR, ROCK};
use crate::rng::Rng;
use crate::{DungeonError, Exit, ExitKind, Purpose};
use tektomancer_tactical::layout::Placement;

const STAIRS_UP: Item = item("prop.stairs", 1, 2, false);
const STAIRS_DOWN: Item = item("prop.stairs_down", 1, 2, false);
const SCONCE: Item = item("prop.torch_sconce", 1, 1, false);
const BRAZIER: Item = item("prop.brazier", 1, 1, true);
const TOMB: Item = item("prop.tomb", 1, 2, true);
const COFFIN: Item = item("prop.coffin", 1, 2, false);
const BONES: Item = item("prop.bone_pile", 1, 1, false);
const SKELETON: Item = item("prop.skeleton", 1, 2, false);
const CANDLES: Item = item("prop.candle_stand", 1, 1, true);
const BED: Item = item("prop.bed", 1, 2, false);
const CHEST: Item = item("prop.chest", 1, 1, false);
const TABLE: Item = item("prop.table", 2, 1, true);
const BENCH: Item = item("prop.bench", 2, 1, false);
const WEAPON_RACK: Item = item("prop.weapon_rack", 2, 1, true);
const ARMOUR: Item = item("prop.armour_stand", 1, 1, true);
const BARREL: Item = item("prop.barrel", 1, 1, true);
const CRATE: Item = item("prop.crate", 1, 1, true);
const SACKS: Item = item("prop.sacks", 1, 1, false);
const CASK_RACK: Item = item("prop.cask_rack", 2, 1, true);
const ALTAR: Item = item("prop.altar", 2, 1, true);
const STATUE: Item = item("prop.statue", 1, 1, true);
const CAGE: Item = item("prop.cage", 1, 1, true);
const COT: Item = item("prop.gaol_cot", 1, 2, false);
const BUCKET: Item = item("prop.bucket", 1, 1, false);
const TREASURE: Item = item("prop.chest_treasure", 1, 1, false);
const RUBBLE: Item = item("prop.rubble_pile", 1, 1, false);
const BANNER: Item = item("prop.banner", 1, 1, true);

/// Furnishes the level: the props, and the stairs among them.
pub(super) fn furnish(
    rng: &mut Rng,
    g: &Grid,
    plan: &Plan,
) -> Result<(Vec<Placement>, Vec<Exit>), DungeonError> {
    let mut d = Dresser::new(g.w, g.h);
    for &edge in plan.openings.keys() {
        let (a, b) = grid::sides(edge);
        for (x, y) in [a, b] {
            if g.floor(x, y) {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                d.keep(x as u32, y as u32);
            }
        }
    }
    let mut exits = Vec::new();
    for (i, it, kind) in [
        (plan.ends.entrance, STAIRS_UP, ExitKind::StairsUp),
        (plan.ends.exit, STAIRS_DOWN, ExitKind::StairsDown),
    ] {
        let room = plan.dressed[i];
        let zone = g.at(room.x, room.y);
        let region = |x: u32, y: u32| g.at(x, y) == zone;
        let area = Area {
            room,
            region: &region,
        };
        let (x, y) = stairs(rng, &mut d, &it, area).ok_or_else(|| {
            DungeonError::Generation(format!("no wall in room {i} takes the {kind:?}"))
        })?;
        exits.push(Exit { kind, x, y });
    }
    for (i, &room) in plan.dressed.iter().enumerate() {
        let zone = zone_of(i);
        let region = |x: u32, y: u32| g.at(x, y) == zone;
        let area = Area {
            room,
            region: &region,
        };
        dress_room(rng, &mut d, plan.purposes[i], area);
        // One or two torches on the walls of every room.
        for _ in 0..1 + u32::from(room.area() > 30) {
            sconce(rng, &mut d, area);
        }
    }
    for (cell, zone) in &plan.cells {
        d.keep(cell.before.0, cell.before.1);
        let region = |x: u32, y: u32| g.at(x, y) == *zone;
        let area = Area {
            room: cell.rect,
            region: &region,
        };
        let _ = d.on_wall(rng, &COT, area, 8);
        let _ = d.free(rng, &BUCKET, area, 0, 6);
    }
    corridors(rng, &mut d, g);
    Ok((d.placements, exits))
}

/// Sets a stair against a random wall of the room and keeps the square at
/// its foot free; that square, or `None` when no wall takes it.
fn stairs(rng: &mut Rng, d: &mut Dresser, it: &Item, area: Area<'_>) -> Option<(u32, u32)> {
    let mut order = SIDES;
    rng.shuffle(&mut order);
    for side in order {
        for _ in 0..12 {
            let Some((at, foot)) = stair_slot(rng, area.room, side) else {
                break;
            };
            if !(area.region)(foot.0, foot.1) || d.is_used(foot.0, foot.1) {
                continue;
            }
            if d.place(it, at, side.rotation(), area.region) {
                d.keep(foot.0, foot.1);
                return Some(foot);
            }
        }
    }
    None
}

/// A random 1 × 2 stair slot against wall `side` of `room`: the
/// footprint's top-left corner and the square at its foot (one beyond the
/// end away from the wall), or `None` when the room is too small.
fn stair_slot(rng: &mut Rng, room: Rect, side: Side) -> Option<((u32, u32), (u32, u32))> {
    match side {
        Side::N | Side::S if room.h >= 3 => {
            let x = room.x + rng.range(0, room.w - 1);
            Some(if side == Side::N {
                ((x, room.y), (x, room.y + 2))
            } else {
                ((x, room.y + room.h - 2), (x, room.y + room.h - 3))
            })
        }
        Side::E | Side::W if room.w >= 3 => {
            let y = room.y + rng.range(0, room.h - 1);
            Some(if side == Side::W {
                ((room.x, y), (room.x + 2, y))
            } else {
                ((room.x + room.w - 2, y), (room.x + room.w - 3, y))
            })
        }
        _ => None,
    }
}

/// A torch on a random wall of the room.
fn sconce(rng: &mut Rng, d: &mut Dresser, area: Area<'_>) {
    for _ in 0..10 {
        let side = SIDES[rng.index(4)];
        if d.at_wall(rng, &SCONCE, area, side) {
            return;
        }
    }
}

/// An occasional torch, rubble or bones in the corridors.
fn corridors(rng: &mut Rng, d: &mut Dresser, g: &Grid) {
    let region = |x: u32, y: u32| g.at(x, y) == CORRIDOR;
    for (x, y) in g.squares().filter(|&(x, y)| region(x, y)) {
        let roll = rng.f();
        if roll < 0.035 {
            // Turned to a neighbouring rock face.
            let (xi, yi) = (i64::from(x), i64::from(y));
            let rock = SIDES.into_iter().find(|side| {
                let (dx, dy) = side.outward();
                g.get(xi + dx, yi + dy) == ROCK
            });
            if let Some(side) = rock {
                let _ = d.place(&SCONCE, (x, y), side.rotation(), &region);
            }
        } else if roll < 0.06 {
            let _ = d.place(&RUBBLE, (x, y), 0, &region);
        } else if roll < 0.07 {
            let _ = d.place(&BONES, (x, y), rng.quarter_turn(), &region);
        }
    }
}

/// `n` tries to stand `it` against the walls.
fn walls(rng: &mut Rng, d: &mut Dresser, area: Area<'_>, it: &Item, n: u32) {
    for _ in 0..n {
        let _ = d.on_wall(rng, it, area, 12);
    }
}

/// [`walls`] with a random number of tries in `lo..=hi`.
fn some(rng: &mut Rng, d: &mut Dresser, area: Area<'_>, it: &Item, (lo, hi): (u32, u32)) {
    let n = rng.range(lo, hi);
    walls(rng, d, area, it, n);
}

fn dress_room(rng: &mut Rng, d: &mut Dresser, purpose: Purpose, area: Area<'_>) {
    let a = area.room.area();
    match purpose {
        Purpose::Entrance => {
            let _ = d.free(rng, &BRAZIER, area, 1, 12);
            some(rng, d, area, &CRATE, (0, 2));
            some(rng, d, area, &BARREL, (0, 2));
        }
        Purpose::Crypt => {
            tombs(rng, d, area);
            some(rng, d, area, &COFFIN, (1, (a / 10).min(4)));
            for _ in 0..rng.range(1, 3) {
                let _ = d.free(rng, &BONES, area, 0, 8);
            }
            if rng.chance(0.6) {
                let _ = d.free(rng, &SKELETON, area, 0, 8);
            }
            some(rng, d, area, &CANDLES, (0, 2));
        }
        Purpose::Barracks => {
            walls(rng, d, area, &BED, (a / 8).clamp(2, 6));
            some(rng, d, area, &CHEST, (1, 3));
            walls(rng, d, area, &WEAPON_RACK, 1);
            some(rng, d, area, &ARMOUR, (0, 2));
            if d.free(rng, &TABLE, area, 1, 12) {
                let _ = d.free(rng, &BENCH, area, 1, 12);
            }
        }
        Purpose::Storage => {
            for _ in 0..(a / 5).clamp(3, 10) {
                let it = [BARREL, CRATE, SACKS, CRATE][rng.index(4)];
                let _ = d.on_wall(rng, &it, area, 12);
            }
            some(rng, d, area, &CASK_RACK, (0, 2));
            if rng.chance(0.5) {
                let _ = d.free(rng, &RUBBLE, area, 0, 6);
            }
        }
        Purpose::Shrine => {
            let side = SIDES[rng.index(4)];
            for _ in 0..12 {
                if d.at_wall(rng, &ALTAR, area, side) {
                    break;
                }
            }
            walls(rng, d, area, &CANDLES, 2);
            some(rng, d, area, &STATUE, (1, 2));
            for _ in 0..rng.range(1, 2) {
                let _ = d.free(rng, &BRAZIER, area, 1, 12);
            }
        }
        Purpose::Prison => {
            for _ in 0..rng.range(1, 2) {
                let _ = d.free(rng, &CAGE, area, 0, 10);
            }
            walls(rng, d, area, &BUCKET, 1);
            walls(rng, d, area, &CHEST, 1);
        }
        Purpose::Treasure => {
            some(rng, d, area, &TREASURE, (2, 3));
            some(rng, d, area, &CHEST, (1, 2));
            some(rng, d, area, &STATUE, (0, 1));
            if rng.chance(0.5) {
                let _ = d.free(rng, &SKELETON, area, 0, 8);
            }
        }
        Purpose::Hall => {
            if d.free(rng, &TABLE, area, 1, 12) {
                for _ in 0..2 {
                    let _ = d.free(rng, &BENCH, area, 1, 12);
                }
            }
            let _ = d.free(rng, &BRAZIER, area, 1, 12);
            some(rng, d, area, &BANNER, (1, 2));
        }
        Purpose::Cavern => {}
    }
}

/// Tombs down the middle of a crypt, all turned along its length.
fn tombs(rng: &mut Rng, d: &mut Dresser, area: Area<'_>) {
    let room = area.room;
    let rot = if room.h >= room.w { 0 } else { 90 };
    let (fw, fh) = turned(&TOMB, rot);
    if room.w < fw + 2 || room.h < fh + 2 {
        return;
    }
    let want = (room.area() / 14).clamp(1, 4);
    let mut placed = 0;
    for _ in 0..30 {
        if placed >= want {
            break;
        }
        let x = room.x + 1 + rng.range(0, room.w - fw - 2);
        let y = room.y + 1 + rng.range(0, room.h - fh - 2);
        placed += u32::from(d.place(&TOMB, (x, y), rot, area.region));
    }
}
