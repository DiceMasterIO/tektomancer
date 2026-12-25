//! Room rectangles by binary space partition, and what each room is for.

use super::passages::{dist, hops, Link};
use crate::grid::{edge_between, EdgeKey, Rect};
use crate::rng::Rng;
use crate::Purpose;
use std::collections::BTreeSet;

/// Smallest BSP leaf side.
const MIN_LEAF: u32 = 7;
/// Largest room side.
const MAX_ROOM: u32 = 12;

/// Splits `r` into leaves.
fn split(rng: &mut Rng, r: Rect, out: &mut Vec<Rect>) {
    let can_v = r.w >= 2 * MIN_LEAF;
    let can_h = r.h >= 2 * MIN_LEAF;
    // Stop early now and then once leaves are modest, for varied sizes.
    if (!can_v && !can_h) || (r.w <= MAX_ROOM + 4 && r.h <= MAX_ROOM + 4 && rng.chance(0.2)) {
        out.push(r);
        return;
    }
    let vertical = match (can_v, can_h) {
        (true, false) => true,
        (false, true) => false,
        _ if r.w * 4 > r.h * 5 => true,
        _ if r.h * 4 > r.w * 5 => false,
        _ => rng.chance(0.5),
    };
    let (first, second) = if vertical {
        let at = rng.range(MIN_LEAF, r.w - MIN_LEAF);
        let (x, w) = (r.x + at, r.w - at);
        (Rect { w: at, ..r }, Rect { x, w, ..r })
    } else {
        let at = rng.range(MIN_LEAF, r.h - MIN_LEAF);
        let (y, h) = (r.y + at, r.h - at);
        (Rect { h: at, ..r }, Rect { y, h, ..r })
    };
    split(rng, first, out);
    split(rng, second, out);
}

/// A room inside a leaf, one square of rock kept on every side.
fn room_in(rng: &mut Rng, leaf: Rect) -> Option<Rect> {
    if leaf.w < 5 || leaf.h < 5 {
        return None;
    }
    let (mw, mh) = ((leaf.w - 2).min(MAX_ROOM), (leaf.h - 2).min(MAX_ROOM));
    let w = rng.range(3.max(mw * 3 / 5), mw);
    let h = rng.range(3.max(mh * 3 / 5), mh);
    Some(Rect {
        x: leaf.x + 1 + rng.range(0, leaf.w - 2 - w),
        y: leaf.y + 1 + rng.range(0, leaf.h - 2 - h),
        w,
        h,
    })
}

/// The rooms of a `w` × `h` map, at least two.
pub(super) fn lay_out(rng: &mut Rng, w: u32, h: u32) -> Vec<Rect> {
    let inside = Rect {
        x: 1,
        y: 1,
        w: w - 2,
        h: h - 2,
    };
    let mut leaves = Vec::new();
    split(rng, inside, &mut leaves);
    let rooms: Vec<Rect> = leaves
        .into_iter()
        .filter_map(|leaf| room_in(rng, leaf))
        .collect();
    if rooms.len() >= 2 {
        return rooms;
    }
    // A tiny map: two rooms side by side.
    let half = ((w - 4) / 2).max(3);
    let column = |x: u32, w: u32| Rect { x, w, ..inside };
    vec![column(1, half - 1), column(half + 2, w - half - 3)]
}

/// The rooms with a fixed role.
pub(super) struct Ends {
    pub(super) entrance: usize,
    /// The room with the stairs down.
    pub(super) exit: usize,
    pub(super) treasure: Option<usize>,
}

/// The entrance near a random corner of the `w` × `h` map, the stairs down
/// farthest from it, and the treasure in the smallest dead end.
pub(super) fn ends(rng: &mut Rng, (w, h): (u32, u32), rooms: &[Rect], links: &[Link]) -> Ends {
    let n = rooms.len();
    let centre = |i: usize| rooms[i].centre();
    let corner = [(0, 0), (w, 0), (0, h), (w, h)][rng.index(4)];
    let entrance = (0..n)
        .min_by_key(|&i| (dist(centre(i), corner), i))
        .unwrap_or(0);
    let far = hops(n, links, entrance);
    let exit = (0..n)
        .filter(|&i| i != entrance)
        .max_by_key(|&i| (far[i], dist(centre(i), centre(entrance)), usize::MAX - i))
        .unwrap_or(0);
    let smallest = |ok: &dyn Fn(usize) -> bool| {
        (0..n)
            .filter(|&i| i != entrance && i != exit && ok(i))
            .min_by_key(|&i| (rooms[i].area(), i))
    };
    let dead_end = |i: usize| links.iter().filter(|l| l.a == i || l.b == i).count() == 1;
    Ends {
        entrance,
        exit,
        treasure: smallest(&dead_end).or_else(|| smallest(&|_| true).filter(|_| n >= 4)),
    }
}

/// What each of the `n` rooms is for: the fixed roles, and a shuffled cycle
/// of purposes for the rest.
pub(super) fn purposes(rng: &mut Rng, n: usize, ends: &Ends) -> Vec<Purpose> {
    let mut cycle = [
        Purpose::Crypt,
        Purpose::Barracks,
        Purpose::Storage,
        Purpose::Shrine,
        Purpose::Prison,
        Purpose::Hall,
    ];
    rng.shuffle(&mut cycle);
    let mut taken = 0;
    (0..n)
        .map(|i| {
            if i == ends.entrance {
                Purpose::Entrance
            } else if Some(i) == ends.treasure {
                Purpose::Treasure
            } else {
                taken += 1;
                cycle[(taken - 1) % cycle.len()]
            }
        })
        .collect()
}

/// A prison cell.
pub(super) struct Cell {
    pub(super) rect: Rect,
    pub(super) gate: EdgeKey,
    /// The room square before the gate.
    pub(super) before: (u32, u32),
}

/// Prison cells along a wall of `room` that no passage touches, the north
/// one if possible, and the part of the room they leave; `None` when the
/// room is too small or both walls are in use.
pub(super) fn cells(room: Rect, touched: &BTreeSet<(u32, u32)>) -> Option<(Vec<Cell>, Rect)> {
    if room.w < 4 || room.h < 5 {
        return None;
    }
    let south = room.y + room.h - 2;
    // Per wall: the cells' first row, the row of their gates, the row before
    // the gates, and the first row left to the room.
    [
        (room.y, room.y + 1, room.y + 2, room.y + 2),
        (south, south, south - 1, room.y),
    ]
    .into_iter()
    .find_map(|(y, gates, before, rest)| {
        let row = Rect { y, h: 2, ..room };
        if touched.iter().any(|&(x, y)| row.contains(x, y)) {
            return None;
        }
        let n = room.w / 2;
        let cells = (0..n)
            .map(|c| {
                let x = room.x + 2 * c;
                let w = if c + 1 == n { room.w - 2 * c } else { 2 };
                Cell {
                    rect: Rect { x, y, w, h: 2 },
                    gate: edge_between((x, gates), (x, before)),
                    before: (x, before),
                }
            })
            .collect();
        let rest = Rect {
            y: rest,
            h: room.h - 2,
            ..room
        };
        Some((cells, rest))
    })
}
