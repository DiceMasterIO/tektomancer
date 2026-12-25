//! Drainage on one level lattice: depression filling, receivers, upstream
//! order and contributing area (logic/02 §fine-formation drainage).

use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

use rayon::prelude::*;

use crate::noise::hash_2d;

use super::buckets::Buckets;
use super::lattice::alloc;
use super::FormationError;

/// Receiver code for "drains to itself" (base level or local sink).
pub const SELF: u8 = 8;
/// Neighbour offsets; codes 0..4 are cardinal, 4..8 diagonal.
pub const NB: [(i64, i64); 8] = [
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (-1, 1),
    (1, -1),
    (-1, -1),
];
/// Integer slope weights: a height drop over a diagonal counts
/// 128/181 (1/sqrt 2 to 0.01%) of the same drop over a cardinal step.
pub const SLOPE_WEIGHT: [i64; 8] = [181, 181, 181, 181, 128, 128, 128, 128];

/// Per-cell flags.
pub const FIXED: u8 = 1;

#[inline]
pub(crate) fn neighbour(i: usize, width: usize, height: usize, k: usize) -> Option<usize> {
    let (x, y) = ((i % width) as i64, (i / width) as i64);
    let (dx, dy) = NB[k];
    let (nx, ny) = (x + dx, y + dy);
    if nx < 0 || ny < 0 || nx >= width as i64 || ny >= height as i64 {
        return None;
    }
    usize::try_from(ny * width as i64 + nx).ok()
}

/// The neighbours of cell `i` that lie on the lattice, in code order.
#[inline]
pub(crate) fn neighbours(i: usize, width: usize, height: usize) -> impl Iterator<Item = usize> {
    (0..8).filter_map(move |k| neighbour(i, width, height, k))
}

/// Marks `FIXED` exactly the open sea: cells at or below sea level that are
/// connected to the domain rim through such cells, plus the rim itself.
/// Enclosed below-sea pockets stay unfixed so a fill lifts them to their
/// spill level instead of publishing them as lakes.
pub fn open_sea_flags(z: &[i32], width: usize, height: usize, flags: &mut [u8]) {
    flag_open_sea(z, width, height, flags, 4);
}

/// [`open_sea_flags`] with eight-neighbour connectivity: the sea exactly as
/// the shared hydrology finds it on a 100 m grid (the D8 component of cells
/// at or below sea level connected to the rim). A lagoon joined to the sea
/// only across a diagonal is sea there; the point-sampled drainage and the
/// shore survey must agree, or they fill or skip what hydrology calls sea.
pub fn open_sea_flags_d8(z: &[i32], width: usize, height: usize, flags: &mut [u8]) {
    flag_open_sea(z, width, height, flags, 8);
}

/// Flags the sea connected over the first `codes` neighbours of [`NB`].
fn flag_open_sea(z: &[i32], width: usize, height: usize, flags: &mut [u8], codes: usize) {
    flags.fill(0);
    let mut stack = Vec::new();
    for i in 0..z.len() {
        let (x, y) = (i % width, i / width);
        if x == 0 || y == 0 || x == width - 1 || y == height - 1 {
            flags[i] = FIXED;
            if z[i] <= 0 {
                stack.push(i);
            }
        }
    }
    while let Some(c) = stack.pop() {
        for n in (0..codes).filter_map(|k| neighbour(c, width, height, k)) {
            if flags[n] == 0 && z[n] <= 0 {
                flags[n] = FIXED;
                stack.push(n);
            }
        }
    }
}

/// Raises every closed depression to its spill level plus a small gradient
/// so that all water reaches a fixed cell (Barnes 2014 priority-flood with
/// epsilon, exact millimetre bucket queue). `next` and `closed` are scratch.
///
/// # Errors
/// Allocation failure for the bucket heads.
pub fn fill(
    z: &mut [i32],
    width: usize,
    height: usize,
    flags: &[u8],
    eps_mm: i32,
    next: &mut [u32],
    closed: &mut [u8],
) -> Result<(), FormationError> {
    let Some(mut queue) = Buckets::of_fixed(z, flags, next, closed)? else {
        return Ok(());
    };
    // Raised cells are served first, in the order they were raised.
    let mut pit: VecDeque<u32> = VecDeque::new();
    while let Some(c) = pit.pop_front().map(|c| c as usize).or_else(|| queue.pop()) {
        let zc = z[c];
        for n in neighbours(c, width, height) {
            if closed[n] != 0 {
                continue;
            }
            closed[n] = 1;
            if z[n] <= zc {
                z[n] = zc.saturating_add(eps_mm);
                pit.push_back(n as u32);
            } else {
                queue.push(z[n], n);
            }
        }
    }
    Ok(())
}

/// A copy of `z` with every closed depression filled (see [`fill`]).
///
/// # Errors
/// Allocation failure.
pub(super) fn filled(
    z: &[i32],
    width: usize,
    height: usize,
    flags: &[u8],
    eps_mm: i32,
) -> Result<Vec<i32>, FormationError> {
    let mut out: Vec<i32> = alloc(z.len())?;
    out.copy_from_slice(z);
    let mut next: Vec<u32> = alloc(z.len())?;
    let mut closed: Vec<u8> = alloc(z.len())?;
    fill(
        &mut out,
        width,
        height,
        flags,
        eps_mm,
        &mut next,
        &mut closed,
    )?;
    Ok(out)
}

/// Closed pits: non-fixed cells with no strictly lower neighbour, ascending.
fn pits(z: &[i32], width: usize, height: usize, flags: &[u8]) -> Vec<u32> {
    (0..z.len())
        .into_par_iter()
        .filter(|&i| flags[i] & FIXED == 0 && !neighbours(i, width, height).any(|n| z[n] < z[i]))
        .map(|i| i as u32)
        .collect()
}

/// Local depression fill: from each closed pit, a small priority flood
/// grows until it pops a cell lower than the running water level; the cell
/// that pushed it is the spill. Every flooded cell is then raised to the
/// spill level plus `eps_mm` per step of breadth-first distance to the
/// spill, so it drains through the spill. Pits are handled in index order,
/// so the result is deterministic. Two local rounds clear almost all pits
/// (MICRO: ~13,000 to ~130); with `exact` any remainder is cleared by the
/// global [`fill`] (logic/02 §fine-formation drainage). With a `grade`
/// seed (recipe 9) flooded cells are graded along a weighted geodesic
/// instead of in breadth-first rings ([`super::grading`]).
///
/// # Errors
/// Allocation failure in the fallback.
#[allow(clippy::too_many_arguments)]
pub fn fill_local(
    z: &mut [i32],
    width: usize,
    height: usize,
    flags: &[u8],
    eps_mm: i32,
    scratch: (&mut [u32], &mut [u8]),
    exact: bool,
    grade: Option<u64>,
) -> Result<(), FormationError> {
    let (stamp, closed) = scratch;
    for _round in 0..2 {
        let pit_list = pits(z, width, height, flags);
        if pit_list.is_empty() {
            return Ok(());
        }
        // Region stamps: 0 = unvisited; region ids start at 1 each round.
        stamp.par_iter_mut().for_each(|s| *s = 0);
        let mut heap: BinaryHeap<Reverse<(i32, u32)>> = BinaryHeap::new();
        let mut region: Vec<u32> = Vec::new();
        let mut queue: VecDeque<(u32, u32)> = VecDeque::new();
        for (id, &p) in pit_list.iter().enumerate() {
            let p = p as usize;
            // An earlier region may already have drained this pit.
            if neighbours(p, width, height).any(|n| z[n] < z[p]) {
                continue;
            }
            let rid = u32::try_from(id + 1).map_err(|_| FormationError::ArithmeticOverflow)?;
            heap.clear();
            region.clear();
            heap.push(Reverse((z[p], p as u32)));
            stamp[p] = rid;
            let mut level = z[p];
            let mut outlet: Option<usize> = None;
            let popped = rid | 0x4000_0000;
            while let Some(Reverse((zc, c))) = heap.pop() {
                let c = c as usize;
                if zc < level || flags[c] & FIXED != 0 {
                    // A fixed outlet above the water level still drains the
                    // region once the region is raised above it.
                    level = level.max(zc);
                    outlet = Some(c);
                    break;
                }
                level = level.max(zc);
                stamp[c] = popped;
                region.push(c as u32);
                for n in neighbours(c, width, height) {
                    if stamp[n] == rid || stamp[n] == popped {
                        continue;
                    }
                    stamp[n] = rid;
                    heap.push(Reverse((z[n], n as u32)));
                }
                if region.len() > 1 << 20 {
                    break; // pathological basin: leave it to the global fill
                }
            }
            let Some(outlet) = outlet else { continue };
            let done = rid | 0x8000_0000;
            if let Some(seed) = grade {
                super::grading::grade_region(
                    z,
                    width,
                    height,
                    stamp,
                    (outlet, level),
                    (popped, done),
                    eps_mm,
                    seed,
                );
                continue;
            }
            // Breadth-first from the outlet (below the water level by
            // construction) through the flooded cells only.
            queue.clear();
            queue.push_back((outlet as u32, 0));
            while let Some((c, dist)) = queue.pop_front() {
                let c = c as usize;
                if c != outlet {
                    let target = level.saturating_add(
                        eps_mm.saturating_mul(i32::try_from(dist).unwrap_or(i32::MAX)),
                    );
                    if z[c] < target {
                        z[c] = target;
                    }
                }
                for n in neighbours(c, width, height) {
                    if stamp[n] == popped {
                        stamp[n] = done;
                        queue.push_back((n as u32, dist + 1));
                    }
                }
            }
        }
    }
    // Mutually draining depression pairs can survive local rounds; they act
    // as one-iteration sinks unless an exact result is required.
    if !exact || pits(z, width, height, flags).is_empty() {
        return Ok(());
    }
    match grade {
        Some(seed) => {
            super::grading::fill_graded(z, width, height, flags, eps_mm, seed, stamp, closed)
        }
        None => fill(z, width, height, flags, eps_mm, stamp, closed),
    }
}

/// Receivers: steepest descent, or with probability `stoch_q16 / 65536`
/// a slope-weighted random downhill neighbour chosen by a deterministic
/// hash. The randomisation averages the eight-direction quantisation away
/// over iterations (logic/02 §fine-formation receivers).
pub fn receivers(
    z: &[i32],
    width: usize,
    height: usize,
    flags: &[u8],
    seed: u64,
    stoch_q16: u32,
    rcv: &mut [u8],
) {
    rcv.par_chunks_mut(width).enumerate().for_each(|(y, row)| {
        for (x, out) in row.iter_mut().enumerate() {
            let i = y * width + x;
            *out = SELF;
            if flags[i] & FIXED != 0 {
                continue;
            }
            let mut best = 0_i64;
            let mut weights = [0_i64; 8];
            let mut total = 0_i64;
            for k in 0..8 {
                let Some(ni) = neighbour(i, width, height, k) else {
                    continue;
                };
                let drop = i64::from(z[i]) - i64::from(z[ni]);
                if drop <= 0 {
                    continue;
                }
                let s = drop * SLOPE_WEIGHT[k];
                weights[k] = s;
                total += s;
                if s > best {
                    best = s;
                    *out = k as u8;
                }
            }
            if stoch_q16 == 0 || total == 0 {
                continue;
            }
            let xi = i32::try_from(x).unwrap_or(0);
            let yi = i32::try_from(y).unwrap_or(0);
            if (hash_2d(seed ^ 0x5710_C4A5, xi, yi) >> 16) >= stoch_q16 {
                continue;
            }
            let pick = (i64::from(hash_2d(seed, xi, yi)) * total) >> 32;
            let mut acc = 0_i64;
            for (k, &wk) in weights.iter().enumerate() {
                acc += wk;
                if wk > 0 && pick < acc {
                    *out = k as u8;
                    break;
                }
            }
        }
    });
}

/// Receiver index of cell `i` (itself for [`SELF`]).
#[inline]
pub fn receiver_index(i: usize, width: usize, height: usize, code: u8) -> usize {
    if code == SELF {
        return i;
    }
    neighbour(i, width, height, usize::from(code)).unwrap_or(i)
}

/// Upstream-first topological order (Kahn), written into `order`.
/// `indeg` is scratch.
pub fn upstream_order(
    rcv: &[u8],
    width: usize,
    height: usize,
    indeg: &mut [u8],
    order: &mut [u32],
) {
    indeg.fill(0);
    for (i, &code) in rcv.iter().enumerate() {
        let r = receiver_index(i, width, height, code);
        if r != i {
            indeg[r] = indeg[r].saturating_add(1);
        }
    }
    let mut len = 0;
    for (i, &d) in indeg.iter().enumerate() {
        if d == 0 {
            order[len] = i as u32;
            len += 1;
        }
    }
    let mut head = 0;
    while head < len {
        let i = order[head] as usize;
        head += 1;
        let r = receiver_index(i, width, height, rcv[i]);
        if r != i {
            indeg[r] -= 1;
            if indeg[r] == 0 {
                order[len] = r as u32;
                len += 1;
            }
        }
    }
    debug_assert_eq!(len, rcv.len(), "receiver graph must be acyclic");
}

/// Steepest-descent receivers of `z` and their upstream-first order.
///
/// # Errors
/// Allocation failure.
pub(super) fn steepest(
    z: &[i32],
    width: usize,
    height: usize,
    flags: &[u8],
) -> Result<(Vec<u8>, Vec<u32>), FormationError> {
    let mut rcv: Vec<u8> = alloc(z.len())?;
    receivers(z, width, height, flags, 0, 0, &mut rcv);
    let mut order: Vec<u32> = alloc(z.len())?;
    let mut indeg: Vec<u8> = alloc(z.len())?;
    upstream_order(&rcv, width, height, &mut indeg, &mut order);
    Ok((rcv, order))
}

/// The sum of `own(i)` over the cells draining through each cell, itself
/// included, saturating: with one per cell, the contributing area in cells.
///
/// # Errors
/// Allocation failure.
pub(super) fn upstream_sum(
    rcv: &[u8],
    width: usize,
    height: usize,
    order: &[u32],
    own: impl Fn(usize) -> u32,
) -> Result<Vec<u32>, FormationError> {
    let mut sum: Vec<u32> = alloc(rcv.len())?;
    for (i, s) in sum.iter_mut().enumerate() {
        *s = own(i);
    }
    for &i in order {
        let i = i as usize;
        let r = receiver_index(i, width, height, rcv[i]);
        if r != i {
            sum[r] = sum[r].saturating_add(sum[i]);
        }
    }
    Ok(sum)
}

/// The donor of cell `i` with the most contributing area, the first in code
/// order on a tie, and its direction code from `i`.
pub(super) fn largest_donor(
    i: usize,
    width: usize,
    height: usize,
    rcv: &[u8],
    area: &[u32],
) -> Option<(usize, u8)> {
    let mut best: Option<(usize, u8)> = None;
    for k in 0..8 {
        let Some(n) = neighbour(i, width, height, k) else {
            continue;
        };
        if rcv[n] != SELF
            && receiver_index(n, width, height, rcv[n]) == i
            && best.is_none_or(|(b, _)| area[n] > area[b])
        {
            best = Some((n, k as u8));
        }
    }
    best
}

/// Contributing area in weighted finest-cell units: each cell contributes
/// `unit * weight[i]` (weights Q8), plus any injected inflow.
pub fn accumulate(
    rcv: &[u8],
    width: usize,
    height: usize,
    order: &[u32],
    unit: u64,
    weight: Option<&[u16]>,
    area: &mut [u64],
) {
    match weight {
        Some(weight) => area
            .par_iter_mut()
            .zip(weight.par_iter())
            .for_each(|(a, &w)| *a = unit * u64::from(w)),
        None => area.par_iter_mut().for_each(|a| *a = unit * 256),
    }
    for &i in order {
        let i = i as usize;
        let r = receiver_index(i, width, height, rcv[i]);
        if r != i {
            area[r] += area[i];
        }
    }
}

#[cfg(test)]
mod tests;
