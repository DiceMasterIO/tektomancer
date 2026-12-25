//! The tactical tile pyramid: a render halved level by level, cut into
//! 512 px tiles (goal 68).
//!
//! Level `max_zoom` is the render itself; level `z − 1` is level `z` halved
//! (rounding up) with the tactical crate's integer premultiplied area
//! average, so every level is deterministic. Tiles are anchored at the
//! top-left; edge tiles are padded with transparent pixels to 512 × 512.

use crate::error::{ServerError, ServerResult};
use std::sync::Arc;
use tektomancer_tactical::Rgba;

/// Tile edge in pixels.
pub const TACTICAL_TILE_PX: u32 = 512;

/// Smallest zoom at which one tile covers the whole render, counted from the
/// full-resolution level: the least `z` with `512 · 2^z ≥ max(width, height)`.
#[must_use]
pub fn max_zoom(width: u32, height: u32) -> u32 {
    let edge = width.max(height).max(1);
    let tiles = edge.div_ceil(TACTICAL_TILE_PX);
    tiles.next_power_of_two().trailing_zeros()
}

/// Pixel size of level `z` of a `width × height` render.
#[must_use]
pub fn level_size(width: u32, height: u32, max_zoom: u32, z: u32) -> (u32, u32) {
    let shift = max_zoom.saturating_sub(z).min(31);
    let f = 1_u64 << shift;
    let down = |v: u32| u32::try_from(u64::from(v).div_ceil(f)).unwrap_or(u32::MAX);
    (down(width).max(1), down(height).max(1))
}

/// Tile columns and rows at level `z`.
#[must_use]
pub fn tile_grid(width: u32, height: u32, max_zoom: u32, z: u32) -> (u32, u32) {
    let (w, h) = level_size(width, height, max_zoom, z);
    (w.div_ceil(TACTICAL_TILE_PX), h.div_ceil(TACTICAL_TILE_PX))
}

/// The answer for a tile outside a pyramid whose deepest level is
/// `max_zoom`.
pub(super) fn outside((z, x, y): (u32, u32, u32), max_zoom: u32) -> ServerError {
    ServerError::NotFound(format!(
        "tile {z}/{x}/{y} is outside the pyramid (zoom 0..={max_zoom})"
    ))
}

/// Every level of a render, `levels[z]` for `z` in `0..=max_zoom`.
///
/// The deepest level is the render itself, shared, not copied: once a
/// pyramid holds a render, the render cache lets it go and a PNG of the
/// same render reads it from here (review 3.6-5: a 128-ppsq render was
/// held twice, so only one fit).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pyramid {
    /// Levels from the most reduced (`z = 0`) to the render itself.
    pub levels: Vec<Arc<Rgba>>,
}

impl Pyramid {
    /// Builds every level of `render`.
    #[must_use]
    pub fn build(render: Arc<Rgba>) -> Self {
        let top = max_zoom(render.width, render.height);
        let mut levels = Vec::with_capacity(top as usize + 1);
        levels.push(render);
        for _ in 0..top {
            let Some(prev) = levels.last() else { break };
            let next = prev.resized(prev.width.div_ceil(2), prev.height.div_ceil(2));
            levels.push(Arc::new(next));
        }
        levels.reverse();
        Self { levels }
    }

    /// The render itself (the deepest level).
    #[must_use]
    pub fn top(&self) -> Option<Arc<Rgba>> {
        self.levels.last().map(Arc::clone)
    }

    /// Deepest zoom level.
    #[must_use]
    pub fn max_zoom(&self) -> u32 {
        u32::try_from(self.levels.len().saturating_sub(1)).unwrap_or(0)
    }

    /// Heap bytes of every level.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.levels.iter().map(|l| l.data.len()).sum()
    }

    /// Cuts tile `(z, x, y)` as 512 × 512 RGBA bytes.
    ///
    /// # Errors
    /// [`ServerError::NotFound`] for tiles outside the pyramid.
    pub fn tile(&self, z: u32, x: u32, y: u32) -> ServerResult<Vec<u8>> {
        let outside = || outside((z, x, y), self.max_zoom());
        let level = self.levels.get(z as usize).ok_or_else(outside)?;
        let (cols, rows) = (
            level.width.div_ceil(TACTICAL_TILE_PX),
            level.height.div_ceil(TACTICAL_TILE_PX),
        );
        if x >= cols || y >= rows {
            return Err(outside());
        }
        let t = TACTICAL_TILE_PX as usize;
        let mut out = vec![0_u8; t * t * 4];
        let (x0, y0) = (x * TACTICAL_TILE_PX, y * TACTICAL_TILE_PX);
        let w = (level.width - x0).min(TACTICAL_TILE_PX) as usize;
        let h = (level.height - y0).min(TACTICAL_TILE_PX) as usize;
        let stride = level.width as usize * 4;
        for row in 0..h {
            let src = (y0 as usize + row) * stride + x0 as usize * 4;
            let dst = row * t * 4;
            out[dst..dst + w * 4].copy_from_slice(&level.data[src..src + w * 4]);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Levels halve, rounding up, until one tile holds the image.
    #[test]
    fn a_render_becomes_levels_of_tiles() {
        let zooms = [512, 513, 1_024, 1_025, 3_840].map(|w| max_zoom(w, 300));
        assert_eq!(zooms, [0, 1, 1, 2, 3]);
        assert_eq!(tile_grid(3_840, 2_176, 3, 3), (8, 5));
        let grey = |v| Arc::new(Rgba::filled(1_100, 600, [v, v, v, 255]));
        let p = Pyramid::build(grey(30));
        assert_eq!((p.max_zoom(), p.top()), (2, Some(grey(30))));
        let sizes = [(275, 150), (550, 300), (1_100, 600)];
        for ((z, level), size) in (0..).zip(&p.levels).zip(sizes) {
            assert_eq!((level.width, level.height), size);
            assert_eq!(level_size(1_100, 600, 2, z), size);
        }
        assert_eq!(p.bytes(), 4 * (275 * 150 + 550 * 300 + 1_100 * 600));
        // The last tile holds 76 columns and 88 rows of the image.
        let tile = p.tile(2, 2, 1).unwrap();
        let alpha = |(x, y): (usize, usize)| tile[(y * 512 + x) * 4 + 3];
        let covered = [(0, 0), (75, 87), (76, 0), (0, 88)].map(alpha);
        assert_eq!(covered, [255, 255, 0, 0]);
        for (z, x, y) in [(3, 0, 0), (2, 3, 0), (2, 0, 2), (0, 1, 0)] {
            let missing = p.tile(z, x, y).unwrap_err();
            assert!(matches!(missing, ServerError::NotFound(_)));
        }
    }
}
