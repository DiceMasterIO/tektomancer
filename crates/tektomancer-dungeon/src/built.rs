//! Built dungeons: BSP rooms, MST corridors plus loops, doors, purposes and
//! dressing.

mod furnish;
mod passages;
mod rooms;

use crate::grid::{self, EdgeKey, Grid, Opening, Rect, CORRIDOR, FIRST_ROOM, ROCK};
use crate::rng::Rng;
use crate::{Door, Dungeon, DungeonError, Params, Purpose, Room, DUNGEON_KIT, ROCK_GROUND};
use std::collections::{BTreeMap, BTreeSet};
use tektomancer_tactical::layout::{Square, TAG_LOCKED, TAG_SECRET};
use tektomancer_tactical::{TacticalLayout, WallRole};

const ROOM_FLOOR: &str = "flagstone";
const CORRIDOR_FLOOR: &str = "stone_floor";

/// The zone of the `i`-th room (or, past the rooms, prison cell).
fn zone_of(i: usize) -> u32 {
    FIRST_ROOM + u32::try_from(i).unwrap_or(0)
}

/// Everything the furnishing reads.
struct Plan {
    ends: rooms::Ends,
    purposes: Vec<Purpose>,
    /// The part of each room that is dressed: all of it, or what its prison
    /// cells leave.
    dressed: Vec<Rect>,
    /// Prison cells and their zones.
    cells: Vec<(rooms::Cell, u32)>,
    openings: BTreeMap<EdgeKey, Opening>,
}

pub(crate) fn generate(p: &Params) -> Result<Dungeon, DungeonError> {
    let mut rng = Rng::new(p.seed ^ 0xB0117);
    let (w, h) = (p.width, p.height);
    let rects = rooms::lay_out(&mut rng, w, h);
    let mut g = Grid::new(w, h);
    for (i, r) in rects.iter().enumerate() {
        g.fill(*r, zone_of(i));
    }
    let centres: Vec<(u32, u32)> = rects.iter().map(Rect::centre).collect();
    let links = passages::links(&mut rng, &centres);
    let entries = passages::carve(&mut rng, &mut g, &centres, &links);
    let ends = rooms::ends(&mut rng, (w, h), &rects, &links);
    let purposes = rooms::purposes(&mut rng, rects.len(), &ends);
    let openings = passages::openings(&mut rng, &entries, ends.treasure);
    let mut plan = Plan {
        ends,
        purposes,
        dressed: rects.clone(),
        cells: Vec::new(),
        openings,
    };
    lock_cells(&mut plan, &mut g, &rects, &entries);

    let mut layout = TacticalLayout::new(&format!("dungeon_{}", p.seed), w, h, ROCK_GROUND);
    pave(&mut layout, &g, rects.len());
    layout.walls = grid::walls(&g, &plan.openings, &BTreeSet::new(), DUNGEON_KIT);
    let (placements, exits) = furnish::furnish(&mut rng, &g, &plan)?;
    layout.placements = placements;
    let doors = layout
        .walls
        .iter()
        .filter(|s| matches!(s.kind, WallRole::Door | WallRole::Gate))
        .map(|s| Door {
            x: s.x,
            y: s.y,
            axis: s.axis,
            locked: s.has_tag(TAG_LOCKED),
            secret: s.has_tag(TAG_SECRET),
        })
        .collect();
    let rooms = rects
        .iter()
        .zip(&plan.purposes)
        .enumerate()
        .map(|(id, (r, &purpose))| Room {
            id,
            purpose,
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
        })
        .collect();
    Ok(Dungeon {
        params: *p,
        rules: grid::rules(&g, &[]),
        layout,
        rooms,
        doors,
        exits,
    })
}

/// Turns the cells of every prison into zones of their own, each behind a
/// locked gate; a prison too small for cells becomes a store.
fn lock_cells(plan: &mut Plan, g: &mut Grid, rects: &[Rect], entries: &passages::Entries) {
    let touched: BTreeSet<(u32, u32)> = entries.values().flat_map(|e| e.squares).collect();
    for (i, &rect) in rects.iter().enumerate() {
        if plan.purposes[i] != Purpose::Prison {
            continue;
        }
        let Some((cells, rest)) = rooms::cells(rect, &touched) else {
            plan.purposes[i] = Purpose::Storage;
            continue;
        };
        for cell in cells {
            let zone = zone_of(rects.len() + plan.cells.len());
            g.fill(cell.rect, zone);
            let gate = Opening::Door(WallRole::Gate, vec![TAG_LOCKED.into()]);
            plan.openings.insert(cell.gate, gate);
            plan.cells.push((cell, zone));
        }
        plan.dressed[i] = rest;
    }
}

/// Lays the floor: flagstones in the `rooms` rooms, stone in the corridors
/// and prison cells.
fn pave(layout: &mut TacticalLayout, g: &Grid, rooms: usize) {
    for (x, y) in g.squares() {
        let ground = match g.at(x, y) {
            ROCK => continue,
            z if z == CORRIDOR || z >= zone_of(rooms) => CORRIDOR_FLOOR,
            _ => ROOM_FLOOR,
        };
        if let Some(sq) = layout.square_mut(x, y) {
            *sq = Square {
                ground: ground.into(),
                elevation_ft: 0,
                water_depth_ft: 0,
                dryness: 0,
            };
        }
    }
}
