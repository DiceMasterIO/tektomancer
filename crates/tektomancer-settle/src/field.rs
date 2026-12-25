//! Neighbourhood fields: box sums over integral images and chamfer distances.

use crate::error::SettleError;
use crate::grid::{filled, Grid};
use crate::num::{iu, ui};

/// Summed-area table for O(1) box sums.
#[derive(Debug, Clone)]
pub struct Integral {
    width: usize,
    height: usize,
    sums: Vec<i64>,
}

impl Integral {
    /// Builds the table from per-cell values.
    ///
    /// # Errors
    /// [`SettleError::Reserve`] when the table cannot be allocated.
    pub fn new(
        width: usize,
        height: usize,
        value: impl Fn(usize) -> i64,
    ) -> Result<Self, SettleError> {
        let w1 = width + 1;
        let mut sums = filled(w1 * (height + 1), 0_i64, "integral image")?;
        for y in 0..height {
            let mut row = 0_i64;
            for x in 0..width {
                row += value(y * width + x);
                sums[(y + 1) * w1 + x + 1] = sums[y * w1 + x + 1] + row;
            }
        }
        Ok(Self {
            width,
            height,
            sums,
        })
    }

    /// Sum and cell count over the square of radius `r` cells around `(x, y)`,
    /// clipped to the grid.
    #[must_use]
    pub fn sum(&self, x: i64, y: i64, r: i64) -> (i64, i64) {
        let x0 = iu(x - r);
        let y0 = iu(y - r);
        let x1 = iu((x + r + 1).min(ui(self.width)));
        let y1 = iu((y + r + 1).min(ui(self.height)));
        if x1 <= x0 || y1 <= y0 {
            return (0, 0);
        }
        let w1 = self.width + 1;
        let s = self.sums[y1 * w1 + x1] - self.sums[y0 * w1 + x1] - self.sums[y1 * w1 + x0]
            + self.sums[y0 * w1 + x0];
        (s, ui((x1 - x0) * (y1 - y0)))
    }

    /// Box sum scaled to per-mille of the box's cell count.
    #[must_use]
    pub fn permille(&self, x: i64, y: i64, r: i64) -> i64 {
        let (s, n) = self.sum(x, y, r);
        if n == 0 {
            0
        } else {
            s * 1000 / n
        }
    }

    /// Box mean.
    #[must_use]
    pub fn mean(&self, x: i64, y: i64, r: i64) -> i64 {
        let (s, n) = self.sum(x, y, r);
        if n == 0 {
            0
        } else {
            s / n
        }
    }
}

/// Chamfer (100 / 141) distance in metres from every cell to the nearest
/// cell where `source` holds, capped at `cap` metres.
///
/// # Errors
/// [`SettleError::Reserve`] when the raster cannot be allocated.
pub fn distance_m(
    grid: &Grid,
    source: impl Fn(usize) -> bool,
    cap: u32,
) -> Result<Vec<u32>, SettleError> {
    let (w, h) = (grid.width, grid.height);
    let mut d = filled(w * h, cap, "distance field")?;
    for (i, v) in d.iter_mut().enumerate() {
        if source(i) {
            *v = 0;
        }
    }
    chamfer(w, h, |i, j, step| {
        let c = d[j].saturating_add(step);
        if c < d[i] {
            d[i] = c;
        }
    });
    Ok(d)
}

/// The two passes of a 100 / 141 chamfer distance over a `w` × `h` raster:
/// calls `relax(i, j, step)` for every cell `i` and neighbour `j` already
/// settled in that pass, `step` metres apart.
pub fn chamfer(w: usize, h: usize, mut relax: impl FnMut(usize, usize, u32)) {
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if x > 0 {
                relax(i, i - 1, 100);
            }
            if y > 0 {
                relax(i, i - w, 100);
                if x > 0 {
                    relax(i, i - w - 1, 141);
                }
                if x + 1 < w {
                    relax(i, i - w + 1, 141);
                }
            }
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            if x + 1 < w {
                relax(i, i + 1, 100);
            }
            if y + 1 < h {
                relax(i, i + w, 100);
                if x + 1 < w {
                    relax(i, i + w + 1, 141);
                }
                if x > 0 {
                    relax(i, i + w - 1, 141);
                }
            }
        }
    }
}

/// Land within `within` metres (chamfer 100 / 141, over land only) of a
/// source cell, reached without ever standing more than `rise_mm` above
/// the source's water level: the ground a quay, a landing or a waterfront
/// can actually use. `level(i)` is the water level a source cell names
/// (`None` for non-sources); sources themselves are included. Expansion is
/// a Dijkstra over `(distance, cell)`, so the result is deterministic.
///
/// # Errors
/// [`SettleError::Reserve`] when the scratch rasters cannot be allocated.
pub fn near_low(
    grid: &Grid,
    level: impl Fn(usize) -> Option<i32>,
    within: u32,
    rise_mm: i32,
) -> Result<Vec<bool>, SettleError> {
    use std::cmp::Reverse;
    use std::collections::BinaryHeap;
    let n = grid.len();
    let mut out = filled(n, false, "waterfront mask")?;
    let mut best = filled(n, u32::MAX, "waterfront distance")?;
    let mut lvl = filled(n, 0_i32, "waterfront level")?;
    let mut heap = BinaryHeap::new();
    for i in 0..n {
        if let Some(l) = level(i) {
            best[i] = 0;
            lvl[i] = l;
            out[i] = true;
            heap.push(Reverse((0_u32, i)));
        }
    }
    while let Some(Reverse((d, a))) = heap.pop() {
        if d > best[a] {
            continue;
        }
        for (b, dx, dy) in grid.neighbours8(a) {
            if !grid.is_land(b) || grid.height_mm[b].saturating_sub(lvl[a]) > rise_mm {
                continue;
            }
            let nd = d + if dx != 0 && dy != 0 { 141 } else { 100 };
            if nd <= within && nd < best[b] {
                best[b] = nd;
                lvl[b] = lvl[a];
                out[b] = true;
                heap.push(Reverse((nd, b)));
            }
        }
    }
    Ok(out)
}

/// Linear ramp: `full` per-mille at or below `lo`, nothing at or above `hi`.
#[must_use]
pub fn falloff(v: i64, lo: i64, hi: i64) -> i64 {
    if v <= lo {
        1000
    } else if v >= hi {
        0
    } else {
        (hi - v) * 1000 / (hi - lo)
    }
}

/// Linear ramp: nothing at or below `lo`, full per-mille at or above `hi`.
#[must_use]
pub fn rise(v: i64, lo: i64, hi: i64) -> i64 {
    1000 - falloff(v, lo, hi)
}
