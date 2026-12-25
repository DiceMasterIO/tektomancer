//! Sprite stamping (goal 62): every prop, wall piece and canopy drawn onto
//! the canvas and its lighting buffers, in draw order.
//!
//! The canvas is cut into bands of rows and the bands are stamped in
//! parallel. Each band replays every sprite in draw order, clipped to its
//! own rows, so each pixel sees exactly the sequence of writes a serial
//! pass would make: the output is byte-identical to stamping one sprite
//! after the other. Canopy silhouettes land `off` pixels below and right of
//! their source; a band writes the silhouette rows it owns, reading the
//! source rows above it, and the write is a maximum, which is
//! order-independent.

use super::lighting::{Buffers, Casts};
use super::terrain::{self, Terrain};
use crate::raster::{blend_px, to_u8, Rgba};
use rayon::prelude::*;
use std::sync::Arc;

/// Rows per band.
const BAND: usize = 16;

/// What a stamped sprite contributes to the lighting buffers.
#[derive(Clone, Copy)]
pub struct Stamp {
    /// Height above the ground in 1/256 ft, if it sweeps a shadow.
    pub height: Option<i32>,
    /// Whether it darkens its surroundings (ambient occlusion).
    pub occludes: bool,
    /// Offset of a canopy's cast silhouette in pixels, if it is a canopy.
    pub crown: Option<i64>,
}

/// One sprite to stamp: its image, top-left pixel and contribution.
pub struct Op {
    /// The scaled, turned sprite.
    pub sprite: Arc<Rgba>,
    /// Top-left pixel column.
    pub ox: i64,
    /// Top-left pixel row.
    pub oy: i64,
    /// What it adds to the lighting buffers.
    pub stamp: Stamp,
}

/// Mutable rows `y0..y0 + rows` of every buffer a stamp writes.
struct Band<'a> {
    y0: usize,
    img: &'a mut [u8],
    water: &'a mut [u8],
    occluders: &'a mut [u8],
    heights: &'a mut [i32],
    tops: &'a mut [u8],
    silhouettes: &'a mut [u8],
}

/// Stamps `ops` in order onto `img` and the buffers, in parallel bands.
pub fn stamp_all(
    img: &mut Rgba,
    buf: &mut Buffers,
    casts: &mut Casts,
    terrain: &Terrain<'_>,
    ops: &[Op],
) {
    let w = img.width as usize;
    if w == 0 || ops.is_empty() {
        return;
    }
    let n = BAND * w;
    let mut bands: Vec<Band<'_>> = img
        .data
        .chunks_mut(n * 4)
        .zip(buf.water.chunks_mut(n))
        .zip(buf.occluders.chunks_mut(n))
        .zip(buf.height_map.chunks_mut(n))
        .zip(casts.tops.chunks_mut(n))
        .zip(casts.silhouettes.chunks_mut(n))
        .enumerate()
        .map(
            |(b, (((((img, water), occluders), heights), tops), silhouettes))| Band {
                y0: b * BAND,
                img,
                water,
                occluders,
                heights,
                tops,
                silhouettes,
            },
        )
        .collect();
    let (cw, ch) = (i64::from(img.width), i64::from(img.height));
    bands
        .par_iter_mut()
        .for_each(|band| band.stamp(ops, terrain, cw, ch));
}

impl Band<'_> {
    fn rows(&self, w: i64) -> i64 {
        i64::try_from(self.water.len()).unwrap_or(0) / w.max(1)
    }

    fn stamp(&mut self, ops: &[Op], terrain: &Terrain<'_>, cw: i64, ch: i64) {
        let y0 = i64::try_from(self.y0).unwrap_or(0);
        let y1 = y0 + self.rows(cw);
        for op in ops {
            let sh = i64::from(op.sprite.height);
            let (lo, hi) = (op.oy.max(y0), (op.oy + sh).min(y1));
            for y in lo..hi {
                self.row(op, y, y0, terrain, cw);
            }
            if let Some(off) = op.stamp.crown {
                // Silhouette rows y here come from source rows y - off.
                let (lo, hi) = ((op.oy + off).max(y0), (op.oy + off + sh).min(y1));
                for y in lo..hi {
                    self.silhouette_row(op, y - off, off, y0, cw, ch);
                }
            }
        }
    }

    /// Source row `y` (canvas coordinates, inside this band) of `op`.
    fn row(&mut self, op: &Op, y: i64, y0: i64, terrain: &Terrain<'_>, cw: i64) {
        let s = op.stamp;
        let sy = u32::try_from(y - op.oy).unwrap_or(0);
        let local = y - y0;
        for sx in 0..op.sprite.width {
            let x = op.ox + i64::from(sx);
            if x < 0 || x >= cw {
                continue;
            }
            let px = op.sprite.get(sx, sy);
            if px[3] == 0 {
                continue;
            }
            let i = usize::try_from(local * cw + x).unwrap_or(0);
            blend_px(&mut self.img[i * 4..i * 4 + 4], px);
            let a = u32::from(px[3]);
            self.water[i] = to_u8(u32::from(self.water[i]) * (255 - a) / 255);
            if s.occludes {
                self.occluders[i] = self.occluders[i].max(px[3]);
            }
            if s.crown.is_some() {
                self.tops[i] = self.tops[i].max(px[3]);
            }
            if let Some(hgt) = s.height {
                if px[3] >= 128 {
                    #[allow(clippy::cast_precision_loss)] // canvas pixels
                    let base = terrain::to_units(terrain.height(x as f32 + 0.5, y as f32 + 0.5));
                    self.heights[i] = self.heights[i].max(base + hgt);
                }
            }
        }
    }

    /// The silhouette cast by source row `y` of a canopy onto row `y + off`,
    /// which lies inside this band.
    fn silhouette_row(&mut self, op: &Op, y: i64, off: i64, y0: i64, cw: i64, ch: i64) {
        if y < 0 || y >= ch {
            return;
        }
        let sy = u32::try_from(y - op.oy).unwrap_or(0);
        let local = y + off - y0;
        for sx in 0..op.sprite.width {
            let x = op.ox + i64::from(sx);
            if x < 0 || x >= cw || x + off >= cw {
                continue;
            }
            let a = op.sprite.get(sx, sy)[3];
            if a == 0 {
                continue;
            }
            let j = usize::try_from(local * cw + x + off).unwrap_or(0);
            self.silhouettes[j] = self.silhouettes[j].max(a);
        }
    }
}
