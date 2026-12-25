//! Per-area derived layers: coast facts and saved river/lake membership.

use crate::contract::coast::{AreaCoast, KindWindow, HALO_CELLS};
use std::cmp::Reverse;
use std::sync::Arc;
use tektomancer::Area;
use tektomancer_core::{CellCoord, AREA_CELLS};

const SIDE: usize = AREA_CELLS as usize;

/// Derived facts for every cell of one area.
#[derive(Debug)]
pub struct AreaDerived {
    /// Coast flags and capped distances.
    pub coast: AreaCoast,
    /// Per cell, 1 + index into `Area::rivers()` of the owning segment; 0 when none.
    pub river_of: Vec<u32>,
    /// Per cell, 1 + index into `Area::lakes()` of the covering lake; 0 when none.
    pub lake_of: Vec<u32>,
}

impl AreaDerived {
    /// Heap bytes, for cache accounting.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.coast.bytes() + (self.river_of.len() + self.lake_of.len()) * 4
    }
}

/// The 3 × 3 block of areas around a target; `None` outside the world.
pub type Neighbourhood = [[Option<Arc<Area>>; 3]; 3];

/// Builds the haloed terrain-kind window for the centre of `hood`.
#[must_use]
pub fn kind_window(hood: &Neighbourhood) -> KindWindow {
    let width = SIDE + 2 * HALO_CELLS;
    let mut kinds = Vec::with_capacity(width * width);
    for wy in 0..width {
        for wx in 0..width {
            // Offset from the centre area's origin, in cells.
            let (ox, oy) = (wx + SIDE - HALO_CELLS, wy + SIDE - HALO_CELLS);
            let (bx, by) = (ox / SIDE, oy / SIDE);
            let kind = hood[by][bx].as_ref().and_then(|area| {
                let (cx, cy) = (ox % SIDE, oy % SIDE);
                let cx = u16::try_from(cx).ok()?;
                let cy = u16::try_from(cy).ok()?;
                area.cell(cx, cy).ok().map(|c| c.terrain)
            });
            kinds.push(kind);
        }
    }
    KindWindow {
        width,
        height: width,
        kinds,
    }
}

/// Per cell, 1 + the index in `items` of the one covering it, 0 when none;
/// where items overlap, the highest `rank` wins.
fn cover<T, R: Ord>(
    items: &[T],
    cells: impl Fn(&T) -> &[CellCoord],
    rank: impl Fn(&T) -> R,
) -> Vec<u32> {
    let mut of = vec![0_u32; SIDE * SIDE];
    for (tag, item) in (1_u32..).zip(items) {
        for at in cells(item) {
            let slot = &mut of[at.index()];
            let held = slot.checked_sub(1).and_then(|i| items.get(i as usize));
            if held.is_none_or(|held| rank(item) > rank(held)) {
                *slot = tag;
            }
        }
    }
    of
}

/// Cell → owning river segment. Where courses overlap (confluences), the
/// highest Strahler order wins, then the lowest segment id.
#[must_use]
pub fn river_index(area: &Area) -> Vec<u32> {
    cover(area.rivers(), |r| &r.course, |r| (r.order, Reverse(r.id)))
}

/// Cell → covering lake; the lowest lake id wins on overlap.
#[must_use]
pub fn lake_index(area: &Area) -> Vec<u32> {
    cover(area.lakes(), |l| &l.cells, |l| Reverse(l.id))
}

/// Derives every per-area layer for the centre of `hood`.
#[must_use]
pub fn derive(hood: &Neighbourhood, centre: &Area) -> AreaDerived {
    AreaDerived {
        coast: AreaCoast::derive(&kind_window(hood), HALO_CELLS, SIDE),
        river_of: river_index(centre),
        lake_of: lake_index(centre),
    }
}
