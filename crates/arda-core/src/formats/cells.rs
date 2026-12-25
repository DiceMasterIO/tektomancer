//! `areas/<ax>_<ay>/cells.bin` — 512x512 fixed-layout rows.
//!
//! Fields are written one at a time in little-endian order. No `unsafe`
//! transmute (`code-prefs.md` §Q1), so the layout is host-independent by
//! construction. Row layout is documented in `02-models.md`.

use super::{
    put_i16, put_i32, put_u16, put_u32, put_u64, take_enum, take_i16, take_i32, take_u16, take_u32,
    take_u64, take_u8,
};
use crate::cell::{Cell, Cover, RoadClass, TerrainKind};
use crate::coords::{CellCoord, AREA_CELLS};
use crate::error::FormatError;
use crate::fixed::{DischargeMilli, HeightMm, RainfallMm, TempCentiC};

/// Bytes per stored cell row.
pub const CELL_BYTES: usize = 39;

/// Cells in one area layer.
const CELL_COUNT: usize = AREA_CELLS as usize * AREA_CELLS as usize;

/// One area tile's full cell grid, row-major.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AreaCells {
    cells: Vec<Cell>,
}

impl AreaCells {
    /// Builds a grid with every cell set to `fill`.
    #[must_use]
    pub fn flat(fill: Cell) -> Self {
        Self {
            cells: vec![fill; CELL_COUNT],
        }
    }

    /// Reads one cell.
    ///
    /// Invariant: `CellCoord` is bounds-checked at construction and the
    /// vector is always `CELL_COUNT` long, so the index cannot escape.
    #[must_use]
    pub fn get(&self, at: CellCoord) -> &Cell {
        &self.cells[at.index()]
    }

    /// Overwrites one cell.
    pub fn set(&mut self, at: CellCoord, cell: Cell) {
        self.cells[at.index()] = cell;
    }

    /// Iterates cells in row-major order.
    pub fn iter(&self) -> impl Iterator<Item = &Cell> {
        self.cells.iter()
    }
}

/// Appends one cell row to `out`.
pub(crate) fn put_cell(out: &mut Vec<u8>, c: &Cell) {
    put_i32(out, c.height.raw());
    out.push(c.terrain as u8);
    out.push(c.cover as u8);
    put_u16(out, c.slope_milli_deg);
    put_u16(out, c.aspect_deg);
    put_i16(out, c.temperature.raw());
    put_u16(out, c.rainfall.raw());
    out.push(c.moisture);
    out.push(c.forest_density);
    put_u32(out, c.drainage_area_cells);
    put_u64(out, c.discharge.raw());
    out.push(c.watercourse_order);
    put_u32(out, c.watercourse_width_dm);
    put_u16(out, c.height_above_river_dm);
    out.push(c.wetness);
    out.push(c.road as u8);
    put_u16(out, c.built_by);
}

/// Reads one cell row at `at`, advancing the cursor.
///
/// # Errors
/// Returns [`FormatError::UnknownDiscriminant`] for a stored enum byte this
/// build does not know.
pub(crate) fn take_cell(path: &str, src: &[u8], at: &mut usize) -> Result<Cell, FormatError> {
    // Fields are read in the order of the stored row.
    Ok(Cell {
        height: HeightMm::new(take_i32(src, at)),
        terrain: take_enum(path, "terrain", TerrainKind::from_u8, src, at)?,
        cover: take_enum(path, "cover", Cover::from_u8, src, at)?,
        slope_milli_deg: take_u16(src, at),
        aspect_deg: take_u16(src, at),
        temperature: TempCentiC::new(take_i16(src, at)),
        rainfall: RainfallMm::new(take_u16(src, at)),
        moisture: take_u8(src, at),
        forest_density: take_u8(src, at),
        drainage_area_cells: take_u32(src, at),
        discharge: DischargeMilli::new(take_u64(src, at)),
        watercourse_order: take_u8(src, at),
        watercourse_width_dm: take_u32(src, at),
        height_above_river_dm: take_u16(src, at),
        wetness: take_u8(src, at),
        road: take_enum(path, "road", RoadClass::from_u8, src, at)?,
        built_by: take_u16(src, at),
    })
}

/// Encodes a full area cell layer.
#[must_use]
pub fn encode_cells(cells: &AreaCells) -> Vec<u8> {
    let mut out = Vec::with_capacity(CELL_COUNT * CELL_BYTES);
    for cell in cells.iter() {
        put_cell(&mut out, cell);
    }
    out
}

/// Decodes a full area cell layer.
///
/// # Errors
/// - [`FormatError::UnexpectedEof`] when the layer is not exactly the
///   expected length.
/// - [`FormatError::UnknownDiscriminant`] for an unrecognised enum byte.
pub fn decode_cells(path: &str, bytes: &[u8]) -> Result<AreaCells, FormatError> {
    let expected = CELL_COUNT * CELL_BYTES;
    if bytes.len() != expected {
        return Err(FormatError::eof(path, bytes.len(), expected));
    }
    let mut cells = Vec::with_capacity(CELL_COUNT);
    let mut at = 0usize;
    for _ in 0..CELL_COUNT {
        cells.push(take_cell(path, bytes, &mut at)?);
    }
    Ok(AreaCells { cells })
}
