//! Dry floors of arid endorheic basins (recipe 7, logic/02 §world-water
//! arid basins): the playa runs stored in `water.bin` layout version 2.

use crate::formats::from_u8;

/// Surface of a dry arid-basin floor (recipe 7, logic/02 §world-water arid
/// basins): the playa around a terminal lake, or the whole floor of a
/// basin whose lake has dried.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PartialOrd, Ord)]
#[repr(u8)]
pub enum PanKind {
    /// White evaporite crust on the low centre of the playa.
    #[default]
    SaltCrust = 0,
    /// Pale clay and silt flats on the playa margin.
    Mudflat = 1,
}

from_u8!(PanKind: SaltCrust, Mudflat);

/// A run of playa cells along one area row: cells `x0..x0 + len` of row `y`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PanRun {
    /// Row.
    pub y: u16,
    /// First column.
    pub x0: u16,
    /// Number of cells.
    pub len: u16,
    /// Surface.
    pub kind: PanKind,
}
