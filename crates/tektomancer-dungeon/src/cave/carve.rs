//! The cellular-automaton caverns, the tunnels that join them, and the mouth.

use super::walk;
use crate::dress::{Side, SIDES};
use crate::grid::{EdgeKey, Grid, FIRST_ROOM, ROCK};
use crate::rng::Rng;
use std::collections::BTreeSet;
use tektomancer_tactical::layout::EdgeAxis;

/// The one cavern zone.
const CAVERN: u32 = FIRST_ROOM;

/// Fraction of the interior seeded as rock.
const FILL: f32 = 0.46;

/// One cellular-automaton cavern; `None` when the main cavern is too
/// small to use.
pub(super) fn caverns(rng: &mut Rng, w: u32, h: u32) -> Option<Grid> {
    let border = |x: u32, y: u32| x == 0 || y == 0 || x + 1 == w || y + 1 == h;
    let mut g = Grid::new(w, h);
    for (x, y) in g.squares().collect::<Vec<_>>() {
        if !border(x, y) && !rng.chance(FILL) {
            g.set(x, y, CAVERN);
        }
    }
    for _ in 0..5 {
        let mut next = g.clone();
        for (x, y) in g.squares() {
            let mut rock = 0;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if !g.floor(i64::from(x) + dx, i64::from(y) + dy) {
                        rock += 1;
                    }
                }
            }
            // The 4-5 rule: rock where most of the 3 x 3 block is rock.
            next.set(
                x,
                y,
                if border(x, y) || rock >= 5 {
                    ROCK
                } else {
                    CAVERN
                },
            );
        }
        g = next;
    }
    // Keep the largest region; tunnel the others of any size to it.
    let mut label = vec![0usize; w as usize * h as usize];
    let mut regions: Vec<Vec<(u32, u32)>> = Vec::new();
    for (x, y) in g.squares().collect::<Vec<_>>() {
        let i = g.idx(x, y);
        if g.zone[i] == ROCK || label[i] != 0 {
            continue;
        }
        let steps = walk(&g, (x, y));
        let squares: Vec<(u32, u32)> = g
            .squares()
            .filter(|&(a, b)| steps[g.idx(a, b)] != u32::MAX)
            .collect();
        for &(a, b) in &squares {
            label[g.idx(a, b)] = regions.len() + 1;
        }
        regions.push(squares);
    }
    let main = (0..regions.len()).max_by_key(|&i| (regions[i].len(), usize::MAX - i))?;
    let interior = (w as usize - 2) * (h as usize - 2);
    if regions[main].len() * 4 < interior {
        return None;
    }
    let mut joined: Vec<(u32, u32)> = regions[main].clone();
    for (i, region) in regions.iter().enumerate() {
        if i == main {
            continue;
        }
        if region.len() < 6 {
            for &(x, y) in region {
                g.set(x, y, ROCK);
            }
            continue;
        }
        let from = region[rng.index(region.len())];
        let to = joined
            .iter()
            .copied()
            .min_by_key(|&(x, y)| (x.abs_diff(from.0) + y.abs_diff(from.1), x, y))?;
        tunnel(rng, &mut g, from, to);
        joined.extend(region.iter().copied());
    }
    Some(g)
}

/// Carves a two-wide winding tunnel from `a` to `b`, never touching the
/// map border.
fn tunnel(rng: &mut Rng, g: &mut Grid, a: (u32, u32), b: (u32, u32)) {
    let (mut x, mut y) = a;
    let mut guard = 0;
    while (x, y) != b && guard < 4 * (g.w + g.h) {
        guard += 1;
        let go_x = x != b.0 && (y == b.1 || rng.chance(0.5));
        if go_x {
            x = if x < b.0 { x + 1 } else { x - 1 };
        } else {
            y = if y < b.1 { y + 1 } else { y - 1 };
        }
        for (dx, dy) in [(0, 0), (1, 0), (0, 1)] {
            let (nx, ny) = (x + dx, y + dy);
            if nx >= 1 && ny >= 1 && nx + 1 < g.w && ny + 1 < g.h {
                g.set(nx, ny, CAVERN);
            }
        }
    }
}

/// Opens a mouth from the cavern to a random map edge; returns the border
/// edges left open and the border square a token arrives on.
pub(super) fn mouth(rng: &mut Rng, g: &mut Grid) -> (BTreeSet<EdgeKey>, (u32, u32)) {
    let (w, h) = (g.w, g.h);
    let side = SIDES[rng.index(4)];
    let edge_dist = |x: u32, y: u32| match side {
        Side::N => y,
        Side::S => h - 1 - y,
        Side::W => x,
        Side::E => w - 1 - x,
    };
    let floor: Vec<(u32, u32)> = g
        .squares()
        .filter(|&(x, y)| g.zone[g.idx(x, y)] != ROCK)
        .collect();
    // Among the floor squares nearest the edge, a random one away from the
    // corners.
    let best = floor
        .iter()
        .map(|&(x, y)| edge_dist(x, y))
        .min()
        .unwrap_or(0);
    let near: Vec<(u32, u32)> = floor
        .iter()
        .copied()
        .filter(|&(x, y)| edge_dist(x, y) <= best + 2)
        .filter(|&(x, y)| x >= 2 && y >= 2 && x + 3 <= w && y + 3 <= h)
        .collect();
    let start = if near.is_empty() {
        floor.first().copied().unwrap_or((w / 2, h / 2))
    } else {
        near[rng.index(near.len())]
    };
    let mut open = BTreeSet::new();
    let (mut x, mut y) = start;
    loop {
        // Two squares wide, across the direction of travel.
        let across = match side {
            Side::N | Side::S => (x + 1, y),
            Side::E | Side::W => (x, y + 1),
        };
        for (a, b) in [(x, y), across] {
            g.set(a, b, CAVERN);
        }
        let at_edge = edge_dist(x, y) == 0;
        if at_edge {
            for (a, b) in [(x, y), across] {
                open.insert(match side {
                    Side::N => (EdgeAxis::Horizontal, a, 0),
                    Side::S => (EdgeAxis::Horizontal, a, h),
                    Side::W => (EdgeAxis::Vertical, 0, b),
                    Side::E => (EdgeAxis::Vertical, w, b),
                });
            }
            return (open, (x, y));
        }
        match side {
            Side::N => y -= 1,
            Side::S => y += 1,
            Side::W => x -= 1,
            Side::E => x += 1,
        }
    }
}
