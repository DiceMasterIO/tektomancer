//! Integer chamfer distances on formation lattices (logic/02
//! §fine-formation littoral). Shared by the littoral pass and its tests.

use super::lattice::alloc;
use super::FormationError;

/// Two-pass 3-4 style chamfer distance in metres (cardinal `d_m`, diagonal
/// `d_m * 181 / 128`) from every cell where `source` holds. Cells beyond
/// reach keep `i32::MAX / 2`.
///
/// # Errors
/// Allocation failure or a spacing that does not fit `i32`.
pub fn chamfer_m(
    source: impl Fn(usize) -> bool,
    w: usize,
    h: usize,
    d_m: i64,
) -> Result<Vec<i32>, FormationError> {
    let mut dist: Vec<i32> = alloc(w * h)?;
    let far = i32::MAX / 2;
    for (i, v) in dist.iter_mut().enumerate() {
        *v = if source(i) { 0 } else { far };
    }
    chamfer(&mut dist, &mut vec![(); w * h], (w, h), steps_m(d_m)?);
    Ok(dist)
}

/// Cost in metres of a cardinal and a diagonal step between nodes `d_m`
/// apart, for [`chamfer`].
pub(super) fn steps_m(d_m: i64) -> Result<(i32, i32), FormationError> {
    let metres = |m: i64| i32::try_from(m).map_err(|_| FormationError::ArithmeticOverflow);
    Ok((metres(d_m.max(1))?, metres(d_m.max(1) * 181 / 128)?))
}

/// Two-pass chamfer over a `w x h` lattice: lowers every `dist` to the
/// shortest path from the cells that start at zero, at `card` a cardinal and
/// `diag` a diagonal step, and hands each cell the `label` of the source it
/// came from, the first found on a tie.
pub(crate) fn chamfer<L: Copy>(
    dist: &mut [i32],
    label: &mut [L],
    (w, h): (usize, usize),
    (card, diag): (i32, i32),
) {
    let mut relax = |i: usize, j: usize, step: i32| {
        let d = dist[j].saturating_add(step);
        if d < dist[i] {
            dist[i] = d;
            label[i] = label[j];
        }
    };
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if x > 0 {
                relax(i, i - 1, card);
            }
            if y > 0 {
                relax(i, i - w, card);
                if x > 0 {
                    relax(i, i - w - 1, diag);
                }
                if x + 1 < w {
                    relax(i, i - w + 1, diag);
                }
            }
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            if x + 1 < w {
                relax(i, i + 1, card);
            }
            if y + 1 < h {
                relax(i, i + w, card);
                if x + 1 < w {
                    relax(i, i + w + 1, diag);
                }
                if x > 0 {
                    relax(i, i + w - 1, diag);
                }
            }
        }
    }
}
