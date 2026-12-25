//! The swept drop shadow of the lighting pass (goal 63): light from the
//! top-left at 45°, cast by the height map.

use super::lighting::{Buffers, Lighting, FADE};
use rayon::prelude::*;

/// Graded shadow mask: light from the top-left at 45°. `reach` carries the
/// tallest occluder height seen along each diagonal, falling by the sun
/// slope each step; a pixel is shadowed where it lies below that line, the
/// more the deeper. Each diagonal is an independent chain, so groups of
/// [`DIAGONALS`] diagonals run in parallel and are scattered back to rows.
pub(super) fn drop_shadows(buf: &Buffers, ppsq: u32, l: &Lighting) -> Vec<u8> {
    let (w, h) = (buf.width as usize, buf.height as usize);
    if w == 0 || h == 0 {
        return Vec::new();
    }
    // Height lost per diagonal pixel step, in 1/256 ft: a step covers √2 px
    // (≈ 1448/1024) and one foot casts `shadow_len·ppsq/1024` px.
    let per_ft = u64::from(l.shadow_len) * u64::from(ppsq);
    let drop = i32::try_from((256 * 1448 / per_ft.max(1)).max(1)).unwrap_or(i32::MAX);
    // Diagonal `e` (0..w + h - 1) holds the pixels with x - y = e - (h - 1).
    let groups: Vec<Vec<u8>> = (0..(w + h - 1).div_ceil(DIAGONALS))
        .into_par_iter()
        .map(|g| {
            let mut out = vec![0u8; h * DIAGONALS];
            let mut carry = [i32::MIN / 2; DIAGONALS];
            for y in 0..h {
                for (k, c) in carry.iter_mut().enumerate() {
                    let Some(x) = (g * DIAGONALS + k + y).checked_sub(h - 1) else {
                        continue;
                    };
                    if x >= w {
                        continue;
                    }
                    let own = buf.height_map[y * w + x];
                    // The chain starts on the top row or the left column.
                    let carried = if x > 0 && y > 0 {
                        *c - drop
                    } else {
                        i32::MIN / 2
                    };
                    let below = carried - own - 128;
                    out[y * DIAGONALS + k] = if below > 0 {
                        u8::try_from((below * 255 / FADE).min(255)).unwrap_or(255)
                    } else {
                        0
                    };
                    *c = own.max(carried);
                }
            }
            out
        })
        .collect();
    let mut mask = vec![0u8; w * h];
    mask.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, m) in row.iter_mut().enumerate() {
            let e = x + h - 1 - y;
            *m = groups[e / DIAGONALS][y * DIAGONALS + e % DIAGONALS];
        }
    });
    mask
}

/// Diagonals per parallel group of [`drop_shadows`].
const DIAGONALS: usize = 64;
