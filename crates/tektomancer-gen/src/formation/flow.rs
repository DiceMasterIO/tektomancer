//! Drained steepest-descent routing for the post-formation passes
//! (logic/02 §fine-formation terraces and shore).
//!
//! Before the final drainage guarantee the lattice still holds exact flats
//! (floodplain floors, infill) and a few closed pits, where plain
//! steepest descent stops. Routing therefore runs on a filled copy (1 mm
//! per cell toward the outlet); the lattice itself is not changed.

use super::drainage::{filled, open_sea_flags, receiver_index, steepest, upstream_sum, FIXED};
use super::lattice::{alloc, Lattice};
use super::FormationError;

/// Receivers, contributing area (cells) and open-sea flags of a lattice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flow {
    /// D8 receiver codes on the filled copy.
    pub rcv: Vec<u8>,
    /// Contributing area in cells, the cell itself included.
    pub area: Vec<u32>,
    /// `FIXED` on open sea (and the domain rim).
    pub open: Vec<u8>,
    /// Upstream-first order.
    pub order: Vec<u32>,
    /// One cell's area, m².
    pub cell_m2: u64,
}

impl Flow {
    /// Receiver index of `i` (itself at an outlet).
    #[must_use]
    pub fn receiver(&self, i: usize, w: usize, h: usize) -> usize {
        receiver_index(i, w, h, self.rcv[i])
    }

    /// Catchment of `i` in km² (rounded down).
    #[must_use]
    pub fn km2(&self, i: usize) -> u64 {
        u64::from(self.area[i]) * self.cell_m2 / 1_000_000
    }

    /// Whether `i` is open sea.
    #[must_use]
    pub fn is_open_sea(&self, i: usize, z: &[i32]) -> bool {
        self.open[i] & FIXED != 0 && z[i] <= 0
    }
}

/// Routes `g` over a drained copy of itself.
///
/// # Errors
/// Allocation failure.
pub fn route(g: &Lattice) -> Result<Flow, FormationError> {
    let (w, h) = (g.width, g.height);
    let mut open: Vec<u8> = alloc(w * h)?;
    open_sea_flags(&g.z, w, h, &mut open);
    let (rcv, order) = steepest(&filled(&g.z, w, h, &open, 1)?, w, h, &open)?;
    let area = upstream_sum(&rcv, w, h, &order, |_| 1)?;
    Ok(Flow {
        rcv,
        area,
        open,
        order,
        cell_m2: g.cell_m2(),
    })
}
