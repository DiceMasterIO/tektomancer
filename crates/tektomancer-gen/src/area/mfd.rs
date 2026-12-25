//! Deterministic Freeman p=1.1 fractional hillslope contribution, used only by erosion.
//! Final saved channels retain the single-receiver topology.
// The legacy square domain stays <=512^2 cells; the checked shared rectangle
// has at most u32::MAX cells. Total area <2^64 Q32; area*weight and the square
// root radicand <2^96. The temporary routing range is i32 terrain plus at most
// u32::MAX millimetres: slope score <2^44, normalization numerator <2^76.
// Fixed-width casts below are safe under those checked domain bounds.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]
use crate::continent::erode::NEIGHBOURS;
use crate::hydrology::HydrologyError;
pub(crate) const ONE: u64 = 1_u64 << 32;
const TABLE: &[u8] = include_bytes!("mfd-p11-q32.bin");
pub(crate) fn weight(x: u64) -> u64 {
    if x >= ONE {
        return ONE;
    }
    let k = (x >> 18) as usize;
    let r = x & ((1 << 18) - 1);
    let at = |i: usize| {
        u64::from_le_bytes([
            TABLE[i * 8],
            TABLE[i * 8 + 1],
            TABLE[i * 8 + 2],
            TABLE[i * 8 + 3],
            TABLE[i * 8 + 4],
            TABLE[i * 8 + 5],
            TABLE[i * 8 + 6],
            TABLE[i * 8 + 7],
        ])
    };
    let a = at(k);
    let b = at(k + 1);
    a + (((b - a) * r) >> 18)
}
pub(crate) fn isqrt(x: u128) -> u128 {
    x.isqrt()
}
/// The lower neighbours of one cell and the weight of its water each takes.
struct Split {
    to: [usize; 8],
    weights: [u64; 8],
    len: usize,
    sum: u64,
}

impl Split {
    /// Freeman weights by slope, drop over distance cross-multiplied, or
    /// `None` where no neighbour of cell `i` is lower. `drop(j)` is the fall
    /// to neighbour `j`.
    fn of(i: usize, width: usize, height: usize, drop: impl Fn(usize) -> i64) -> Option<Self> {
        let (x, y) = ((i % width) as i64, (i / width) as i64);
        let mut to = [0_usize; 8];
        let mut scores = [0_u64; 8];
        let mut len = 0;
        for (dx, dy) in NEIGHBOURS {
            let (nx, ny) = (x + i64::from(dx), y + i64::from(dy));
            if nx < 0 || ny < 0 || nx >= width as i64 || ny >= height as i64 {
                continue;
            }
            let j = ny as usize * width + nx as usize;
            let drop = drop(j);
            if drop > 0 {
                to[len] = j;
                scores[len] = drop as u64 * if dx != 0 && dy != 0 { 1000 } else { 1414 };
                len += 1;
            }
        }
        let steepest = scores[..len].iter().copied().max()?;
        let mut weights = [0_u64; 8];
        let mut sum = 0;
        for (w, &score) in weights.iter_mut().zip(&scores[..len]) {
            *w = weight(((u128::from(score) << 32) / u128::from(steepest)) as u64);
            sum += *w;
        }
        Some(Self {
            to,
            weights,
            len,
            sum,
        })
    }

    /// Each receiver with its part of `area`. The last takes what the
    /// others' floored parts leave, so nothing is lost.
    fn shares(&self, area: u64) -> impl Iterator<Item = (usize, u64)> + '_ {
        let mut remaining = area;
        (0..self.len).map(move |k| {
            let share = if k + 1 == self.len {
                remaining
            } else {
                (u128::from(area) * u128::from(self.weights[k]) / u128::from(self.sum)) as u64
            };
            remaining -= share;
            (self.to[k], share)
        })
    }
}

/// Shared-domain variant (`logic/02`, shared terrain correction). The routing
/// flood supplies every row-major index exactly once in ascending level order.
/// Its reverse is already a topological traversal, avoiding a whole-world sort.
/// No allocation occurs here. At most u32::MAX cells keeps total Q32 area in u64;
/// the routing level interval is i32 terrain plus at most u32::MAX millimetres.
pub(crate) fn accumulate_rectangular(
    h: &[i64],
    width: usize,
    height: usize,
    order: &[u32],
    area: &mut [u64],
) -> Result<(), HydrologyError> {
    let count = width
        .checked_mul(height)
        .filter(|&count| width >= 2 && height >= 2 && count <= u32::MAX as usize)
        .ok_or(HydrologyError::TerrainPreparation("invalid MFD rectangle"))?;
    if h.len() != count || order.len() != count || area.len() != count {
        return Err(HydrologyError::TerrainPreparation("MFD buffer length"));
    }
    if h.iter().any(|&level| {
        level < i64::from(i32::MIN) || level > i64::from(i32::MAX) + i64::from(u32::MAX)
    }) {
        return Err(HydrologyError::TerrainPreparation(
            "MFD routing level range",
        ));
    }
    area.fill(ONE);
    let mut terminal_total = 0_u128;
    for &raw in order.iter().rev() {
        let i = raw as usize;
        if i >= count {
            return Err(HydrologyError::TerrainPreparation("MFD routing index"));
        }
        let Some(split) = Split::of(i, width, height, |j| h[i] - h[j]) else {
            terminal_total += u128::from(area[i]);
            continue;
        };
        for (j, share) in split.shares(area[i]) {
            area[j] = area[j]
                .checked_add(share)
                .ok_or(HydrologyError::Overflow("shared fractional catchment"))?;
        }
    }
    if terminal_total != count as u128 * u128::from(ONE) {
        return Err(HydrologyError::InconsistentTopology(
            "shared fractional catchment conservation",
        ));
    }
    Ok(())
}
