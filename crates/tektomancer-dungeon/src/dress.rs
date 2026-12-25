//! Prop placement shared by both generators: footprints, rotations,
//! against-wall slots and a connectivity guard, so no blocking prop ever
//! cuts a room (or the cavern) in two or stands in a doorway.

use crate::grid::Rect;
use crate::rng::Rng;
use tektomancer_tactical::layout::{AssetRef, Placement};

/// A prop or rock to place.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Item {
    /// Asset id.
    pub(crate) id: &'static str,
    /// Footprint before rotation.
    pub(crate) w: u32,
    pub(crate) h: u32,
    /// Blocks movement in either the placeholder or the AI library: the
    /// connectivity guard assumes the worst.
    pub(crate) blocks: bool,
}

pub(crate) const fn item(id: &'static str, w: u32, h: u32, blocks: bool) -> Item {
    Item { id, w, h, blocks }
}

/// Where props may go: a room's rectangle and the squares of its zone.
#[derive(Clone, Copy)]
pub(crate) struct Area<'a> {
    pub(crate) room: Rect,
    pub(crate) region: &'a dyn Fn(u32, u32) -> bool,
}

/// Which wall of a room a prop backs onto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    N,
    E,
    S,
    W,
}

pub(crate) const SIDES: [Side; 4] = [Side::N, Side::E, Side::S, Side::W];

impl Side {
    /// The clockwise rotation that turns an asset's north (its back) to
    /// this wall.
    pub(crate) fn rotation(self) -> u16 {
        match self {
            Self::N => 0,
            Self::E => 90,
            Self::S => 180,
            Self::W => 270,
        }
    }

    /// One step through this wall.
    pub(crate) fn outward(self) -> (i64, i64) {
        match self {
            Self::N => (0, -1),
            Self::E => (1, 0),
            Self::S => (0, 1),
            Self::W => (-1, 0),
        }
    }
}

/// Footprint after a rotation.
pub(crate) fn turned(it: &Item, rot: u16) -> (u32, u32) {
    if rot.is_multiple_of(180) {
        (it.w, it.h)
    } else {
        (it.h, it.w)
    }
}

/// Placement state over the whole map.
pub(crate) struct Dresser {
    w: u32,
    h: u32,
    /// Squares covered by any prop.
    pub(crate) occupied: Vec<bool>,
    /// Squares covered by a blocking prop.
    pub(crate) blocked: Vec<bool>,
    /// Squares that must stay free: doorways, stair feet.
    pub(crate) keep: Vec<bool>,
    /// Water squares: walkable (wading or swimming) for the connectivity
    /// guard, but nothing is placed on them.
    pub(crate) wet: Vec<bool>,
    pub(crate) placements: Vec<Placement>,
}

impl Dresser {
    pub(crate) fn new(w: u32, h: u32) -> Self {
        let n = w as usize * h as usize;
        Self {
            w,
            h,
            occupied: vec![false; n],
            blocked: vec![false; n],
            keep: vec![false; n],
            wet: vec![false; n],
            placements: Vec::new(),
        }
    }

    fn idx(&self, x: u32, y: u32) -> usize {
        y as usize * self.w as usize + x as usize
    }

    /// Whether a prop covers `(x, y)` or it must stay free.
    pub(crate) fn is_used(&self, x: u32, y: u32) -> bool {
        x >= self.w || y >= self.h || {
            let i = self.idx(x, y);
            self.occupied[i] || self.keep[i] || self.wet[i]
        }
    }

    pub(crate) fn keep(&mut self, x: u32, y: u32) {
        if x < self.w && y < self.h {
            let i = self.idx(x, y);
            self.keep[i] = true;
        }
    }

    /// Places `it` with its footprint's top-left at `(x0, y0)` turned by
    /// `rot`, when every covered square is in `region`, free and not kept,
    /// and (for a blocking prop) the region's open squares stay connected.
    pub(crate) fn place(
        &mut self,
        it: &Item,
        (x0, y0): (u32, u32),
        rot: u16,
        region: &dyn Fn(u32, u32) -> bool,
    ) -> bool {
        let (fw, fh) = turned(it, rot);
        if x0 + fw > self.w || y0 + fh > self.h {
            return false;
        }
        let cells: Vec<(u32, u32)> = (y0..y0 + fh)
            .flat_map(|y| (x0..x0 + fw).map(move |x| (x, y)))
            .collect();
        if cells.iter().any(|&(x, y)| {
            let i = self.idx(x, y);
            !region(x, y) || self.occupied[i] || self.keep[i] || self.wet[i]
        }) {
            return false;
        }
        if it.blocks {
            for &(x, y) in &cells {
                let i = self.idx(x, y);
                self.blocked[i] = true;
            }
            if !self.connected(region) {
                for &(x, y) in &cells {
                    let i = self.idx(x, y);
                    self.blocked[i] = false;
                }
                return false;
            }
        }
        for &(x, y) in &cells {
            let i = self.idx(x, y);
            self.occupied[i] = true;
        }
        #[allow(clippy::cast_precision_loss)] // map sides are at most 160
        let (cx, cy) = (x0 as f32 + fw as f32 / 2.0, y0 as f32 + fh as f32 / 2.0);
        self.placements.push(Placement {
            asset: AssetRef::Id(it.id.to_string()),
            x: cx,
            y: cy,
            rotation: rot,
            mirror: false,
        });
        true
    }

    /// Whether the unblocked squares of `region` form one piece. Every try at
    /// a blocking prop asks this, so it reads `region` once per square and
    /// then walks the mask.
    fn connected(&self, region: &dyn Fn(u32, u32) -> bool) -> bool {
        let mut open = Vec::with_capacity(self.blocked.len());
        for y in 0..self.h {
            for x in 0..self.w {
                open.push(region(x, y) && !self.blocked[self.idx(x, y)]);
            }
        }
        let Some(first) = open.iter().position(|&o| o) else {
            return true;
        };
        // Takes out the squares joined to the first one; none may be left.
        let w = self.w as usize;
        let mut stack = vec![first];
        open[first] = false;
        while let Some(i) = stack.pop() {
            let x = i % w;
            for (inside, n) in [
                (i >= w, i.wrapping_sub(w)),
                (x + 1 < w, i + 1),
                (i + w < open.len(), i + w),
                (x > 0, i.wrapping_sub(1)),
            ] {
                if inside && open[n] {
                    open[n] = false;
                    stack.push(n);
                }
            }
        }
        !open.contains(&true)
    }

    /// Tries `tries` random slots against the walls of the room.
    pub(crate) fn on_wall(&mut self, rng: &mut Rng, it: &Item, area: Area<'_>, tries: u32) -> bool {
        (0..tries).any(|_| {
            let side = SIDES[rng.index(4)];
            self.at_wall(rng, it, area, side)
        })
    }

    /// One random slot against wall `side` of the room.
    pub(crate) fn at_wall(
        &mut self,
        rng: &mut Rng,
        it: &Item,
        Area { room, region }: Area<'_>,
        side: Side,
    ) -> bool {
        let rot = side.rotation();
        let (fw, fh) = turned(it, rot);
        if fw > room.w || fh > room.h {
            return false;
        }
        let at = match side {
            Side::N => (room.x + rng.range(0, room.w - fw), room.y),
            Side::S => (room.x + rng.range(0, room.w - fw), room.y + room.h - fh),
            Side::E => (room.x + room.w - fw, room.y + rng.range(0, room.h - fh)),
            Side::W => (room.x, room.y + rng.range(0, room.h - fh)),
        };
        self.place(it, at, rot, region)
    }

    /// Tries `tries` random free-standing positions inside the room shrunk
    /// by `margin`, in a random quarter turn.
    pub(crate) fn free(
        &mut self,
        rng: &mut Rng,
        it: &Item,
        Area { room, region }: Area<'_>,
        margin: u32,
        tries: u32,
    ) -> bool {
        (0..tries).any(|_| {
            let rot = rng.quarter_turn();
            let (fw, fh) = turned(it, rot);
            if room.w < fw + 2 * margin || room.h < fh + 2 * margin {
                return false;
            }
            let x = room.x + margin + rng.range(0, room.w - fw - 2 * margin);
            let y = room.y + margin + rng.range(0, room.h - fh - 2 * margin);
            self.place(it, (x, y), rot, region)
        })
    }
}
