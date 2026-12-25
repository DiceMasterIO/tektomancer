//! Ground blend weights: up to four keys per pixel (goal 62), from the
//! warped per-square ground types.

use super::Ground;
use crate::compose::field::{corners_world, world_square};

/// Maximum warp in squares; typical displacements are about a third of it.
const WARP: f32 = 0.6;
/// Warp and roughening left on a crisp border, as a share of the natural.
const CRISP_WARP: f32 = 0.12;
const CRISP_ROUGH: f32 = 0.1;

// Pixel indices of a bounded canvas.
#[allow(clippy::cast_precision_loss)]
impl Ground<'_> {
    /// The raw weights governing pixel `(px, py)`. With an even ppsq they
    /// are computed once per 2 × 2 block, at its top-left pixel: square
    /// edges (and so walls) then fall on block edges, and the per-pixel
    /// texture detail of the height blend hides the 2-pixel quantisation.
    pub(super) fn block_weights(&self, px: u32, py: u32) -> Weights {
        let (bx, by) = if self.frame.ppsq.is_multiple_of(2) {
            (px & !1, py & !1)
        } else {
            (px, py)
        };
        let f = self.fields.at(bx as f32 + 0.5, by as f32 + 0.5);
        self.weights(bx, by, &f)
    }

    /// Raw (pre height-blend) weights at a pixel.
    fn weights(&self, px: u32, py: u32, f: &[f32; 6]) -> Weights {
        let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
        let (own, oi) = self.own(px, py);
        if self.uniform[oi] {
            return Weights::one(self.grid[oi]);
        }
        let (dx, dy) = (f[0], f[1]);
        let walled = self.walls.near(own.0, own.1);
        // Warped positions are taken in world squares, so adjacent windows
        // agree bit for bit.
        let origin = self.frame.origin;
        let (uw, vw) = self.frame.world_sq(fx, fy);
        // Never warp through a wall: retry with less warp so borders near
        // walls stay noise-shaped instead of snapping to the own square.
        let (mut wx, mut wy) = (uw, vw);
        let crisp = self.crisp[oi];
        let warp = if crisp { WARP * CRISP_WARP } else { WARP };
        for amp in [warp, warp * 0.5, warp * 0.25] {
            let (x, y) = (uw + amp * dx, vw + amp * dy);
            if !walled
                || !self
                    .walls
                    .separated(own, world_square(self.layout, origin, x, y))
            {
                (wx, wy) = (x, y);
                break;
            }
        }
        let mut acc = Weights::default();
        for (x, y, w) in corners_world(self.layout, origin, wx, wy) {
            if walled && self.walls.separated(own, (x, y)) {
                continue;
            }
            acc.add(self.key_at(x, y), w);
        }
        if acc.n <= 1 {
            return Weights::one(if acc.n == 1 {
                acc.k[0].0
            } else {
                self.grid[oi]
            });
        }
        let mut total = 0.0;
        for e in &mut acc.k[..acc.n] {
            let rough = self.keys[e.0].rough.at(fx, fy);
            let r = e.1 * (1.0 + 0.75 * rough * if crisp { CRISP_ROUGH } else { 1.0 });
            // Sharpen: w^4 keeps the transition soft but narrow; a parcel
            // edge takes w^12, a clean line a few pixels wide.
            let r4 = r * r * r * r;
            e.1 = if crisp { r4 * r4 * r4 } else { r4 };
            total += e.1;
        }
        // Normalise and drop negligible keys (under 1 %): they could not
        // win the height blend and would only cost texture fetches.
        let mut kept = Weights::default();
        let mut sum = 0.0;
        for e in &acc.k[..acc.n] {
            let w = e.1 / total.max(1e-12);
            if w >= 0.01 {
                kept.k[kept.n] = (e.0, w);
                kept.n += 1;
                sum += w;
            }
        }
        if kept.n == 0 {
            return Weights::one(self.grid[oi]);
        }
        for e in &mut kept.k[..kept.n] {
            e.1 /= sum;
        }
        kept
    }
}

/// Blend weights at a pixel: up to four `(key, weight)` pairs.
#[derive(Clone, Copy, Default)]
pub(super) struct Weights {
    pub(super) n: usize,
    pub(super) k: [(usize, f32); 4],
}

impl Weights {
    pub(super) fn one(key: usize) -> Self {
        Self {
            n: 1,
            k: [(key, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)],
        }
    }

    /// The share of the weight on keys for which `pick` holds.
    pub(super) fn share(&self, pick: impl Fn(usize) -> bool) -> f32 {
        let (mut on, mut all) = (0.0, 0.0);
        for e in &self.k[..self.n] {
            all += e.1;
            if pick(e.0) {
                on += e.1;
            }
        }
        on / all.max(1e-6)
    }

    pub(super) fn add(&mut self, key: usize, w: f32) {
        for e in &mut self.k[..self.n] {
            if e.0 == key {
                e.1 += w;
                return;
            }
        }
        if self.n < 4 {
            self.k[self.n] = (key, w);
            self.n += 1;
        }
    }
}
