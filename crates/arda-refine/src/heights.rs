//! Play elevation at any global square, exactly as the blocks draw it
//! (logic/09 §elevation), for layers that level ground they own against
//! the refined terrain beside it: a town's building floors are level with
//! the street at their door wherever the window is cut (goal 46).
//!
//! A query gathers the context and channel pieces the square's own block
//! reads ([`Ctx::gather`], [`crate::rivers::pieces`]), once per cell, and
//! evaluates the block's physical field at that one square, so the answer
//! is the block's `elevation_ft` there, bank shaping and shores included.

use crate::block::contour_ft;
use crate::context::{Ctx, N};
use crate::error::RefineError;
use crate::rivers::Piece;
use crate::source::{CellKey, Source};
use crate::terrain::{physical, Phys, Water};
use std::collections::BTreeMap;

/// Refined play elevation by global square, caching each cell's context.
#[derive(Debug, Default)]
pub struct Heights {
    cells: BTreeMap<CellKey, (Ctx, Vec<Piece>)>,
}

impl Heights {
    /// An empty cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The `elevation_ft` the refined block of square `(gx, gy)` gives it:
    /// absolute feet in 5-ft steps (water squares give their bed).
    ///
    /// # Errors
    /// A world layer failed to read.
    pub fn elevation_ft(&mut self, src: &dyn Source, gx: i64, gy: i64) -> Result<i16, RefineError> {
        Ok(self.phys(src, gx, gy)?.map_or(0, |p| contour_ft(p.elev_m)))
    }

    /// Whether the refined block of square `(gx, gy)` lays lake or sea
    /// water there (a ferry's open water, review 3.5-9).
    ///
    /// # Errors
    /// A world layer failed to read.
    pub fn open_water(&mut self, src: &dyn Source, gx: i64, gy: i64) -> Result<bool, RefineError> {
        Ok(self
            .phys(src, gx, gy)?
            .is_some_and(|p| matches!(p.water, Water::Lake | Water::Sea)))
    }

    fn phys(&mut self, src: &dyn Source, gx: i64, gy: i64) -> Result<Option<Phys>, RefineError> {
        let cell = CellKey::new(gx.div_euclid(N), gy.div_euclid(N));
        let (ctx, pieces) = match self.cells.entry(cell) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => {
                let ctx = Ctx::gather(src, cell)?;
                let pieces = crate::rivers::pieces(&ctx);
                e.insert((ctx, pieces))
            }
        };
        let grid = physical(ctx, pieces, gx, gy, 1);
        Ok(grid.data.first().copied())
    }
}
