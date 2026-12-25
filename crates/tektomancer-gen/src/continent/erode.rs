//! Continent-scale hillslope creep on the 1 km working grid (`logic/01` step 2).
//!
//! The 1 km stage softens hillslopes across the whole continent. Stream-power
//! incision belongs to the shared 100 m terrain evolution: cutting the coarse
//! grid first creates artificial D8 trenches that survive fine refinement.

/// The eight neighbour offsets, fixed order.
pub(crate) const NEIGHBOURS: [(i32, i32); 8] = [
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
];

/// Hillslope creep iterations at continent scale.
pub const ITERATIONS: u32 = 25;

/// Hillslope creep, as a fraction of the nine-point Laplacian.
const CREEP_NUM: i64 = 4;
const CREEP_DEN: i64 = 100;

/// Runs global hillslope creep over the 1 km grid, in place.
pub fn erode_continent(heights: &mut [i32], w: i32, h: i32) {
    let count = usize::try_from(w * h).unwrap_or(0);
    if count == 0 || heights.len() != count {
        return;
    }
    let idx = |x: i32, y: i32| usize::try_from(y * w + x).unwrap_or(0);

    for _ in 0..ITERATIONS {
        let mut next = heights.to_vec();

        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let i = idx(x, y);
                let here = heights[i];
                if here <= 0 {
                    continue; // the sea is the floor
                }
                let stride = usize::try_from(w).unwrap_or(1);
                let dz = CREEP_NUM * laplacian(heights, i, stride) / CREEP_DEN;

                next[i] = i32::try_from((i64::from(here) + dz).clamp(1, i64::from(i32::MAX)))
                    .unwrap_or(i32::MAX);
            }
        }
        heights.copy_from_slice(&next);
    }
}

/// Isotropic nine-point Laplacian at interior cell `i` of a `stride`-wide
/// grid, for hillslope creep.
///
/// The five-point form uses only orthogonal neighbours, so it smooths along
/// the axes differently from the diagonals and imprints axis-aligned
/// structure over a run. Steepest descent then follows it and rivers come
/// out as straight combs: the diagonal share of flow directions sat at 14%.
pub(crate) fn laplacian(heights: &[i32], i: usize, stride: usize) -> i64 {
    let orth = i64::from(heights[i - 1])
        + i64::from(heights[i + 1])
        + i64::from(heights[i - stride])
        + i64::from(heights[i + stride]);
    let diag = i64::from(heights[i - stride - 1])
        + i64::from(heights[i - stride + 1])
        + i64::from(heights[i + stride - 1])
        + i64::from(heights[i + stride + 1]);
    (4 * orth + diag - 20 * i64::from(heights[i])) / 6
}

/// Priority-flood to a routing surface with a strictly downhill path from
/// every cell to the rim: +1 mm per cell across a filled flat.
pub(crate) fn fill(heights: &[i32], w: i32, h: i32) -> Vec<i32> {
    flood(heights, w, h, 1)
}

/// Priority-flood from the rim, which is never raised: every other cell
/// rises to at least `step` mm above the neighbour that reached it. A zero
/// `step` gives the exact physical spill surface.
///
/// Determinism: the heap key is `(height, y, x)`. `BinaryHeap` leaves the
/// order of equal keys unspecified, and a bare height key would give a
/// different surface between runs — passing locally while breaking the
/// cross-platform golden gate.
pub(crate) fn flood(heights: &[i32], w: i32, h: i32, step: i32) -> Vec<i32> {
    use std::cmp::Reverse;
    use std::collections::BinaryHeap;
    let idx = |x: i32, y: i32| usize::try_from(y * w + x).unwrap_or(0);
    let mut surface = heights.to_vec();
    let mut seen = vec![false; heights.len()];
    let mut heap: BinaryHeap<Reverse<(i32, i32, i32)>> = BinaryHeap::new();

    for y in 0..h {
        for x in 0..w {
            if x != 0 && y != 0 && x != w - 1 && y != h - 1 {
                continue;
            }
            let i = idx(x, y);
            seen[i] = true;
            heap.push(Reverse((heights[i], y, x)));
        }
    }
    while let Some(Reverse((level, y, x))) = heap.pop() {
        for (dx, dy) in NEIGHBOURS {
            let (nx, ny) = (x + dx, y + dy);
            if nx < 0 || ny < 0 || nx >= w || ny >= h {
                continue;
            }
            let ni = idx(nx, ny);
            if seen[ni] {
                continue;
            }
            seen[ni] = true;
            surface[ni] = heights[ni].max(level.saturating_add(step));
            heap.push(Reverse((surface[ni], ny, nx)));
        }
    }
    surface
}

/// The neighbour every cell of a filled surface drains to: steepest
/// descent, drop over distance by cross multiplication; `None` at a root.
pub(crate) fn steepest_descent(filled: &[i32], w: i32, h: i32) -> Vec<Option<u32>> {
    let idx = |x: i32, y: i32| usize::try_from(y * w + x).unwrap_or(0);
    let mut downstream: Vec<Option<u32>> = Vec::with_capacity(filled.len());
    for y in 0..h {
        for x in 0..w {
            let here = i64::from(filled[idx(x, y)]);
            let mut best: Option<(i64, u32)> = None;
            for (dx, dy) in NEIGHBOURS {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= w || ny >= h {
                    continue;
                }
                let ni = idx(nx, ny);
                let drop = here - i64::from(filled[ni]);
                if drop <= 0 {
                    continue;
                }
                let score = drop * if dx != 0 && dy != 0 { 1000 } else { 1414 };
                if best.is_none_or(|(bs, _)| score > bs) {
                    best = Some((score, u32::try_from(ni).unwrap_or(0)));
                }
            }
            downstream.push(best.map(|(_, n)| n));
        }
    }
    downstream
}

/// The cells of a surface from high to low, so upstream comes first; ties
/// by index keep the order total.
pub(crate) fn high_to_low(surface: &[i32]) -> Vec<u32> {
    use std::cmp::Reverse;
    let mut order: Vec<(Reverse<i32>, u32)> =
        surface.iter().copied().map(Reverse).zip(0..).collect();
    order.sort_unstable();
    order.into_iter().map(|(_, i)| i).collect()
}

#[cfg(test)]
#[allow(clippy::cast_sign_loss)]
mod tests {
    use super::*;
    use crate::formation::tests::case;

    #[test]
    fn erosion_is_pinned_and_keeps_the_sea() {
        let (w, h) = (60_i32, 60_i32);
        // A dome with a sea pocket in the middle.
        let base: Vec<i32> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                if (25..35).contains(&x) && (25..35).contains(&y) {
                    -12_000
                } else {
                    2_000_000 - ((x - w / 2).abs() + (y - h / 2).abs()) * 12_000
                }
            })
            .collect();
        let mut eroded = base.clone();
        erode_continent(&mut eroded, w, h);
        assert!(base.iter().zip(&eroded).all(|(&a, &b)| a > 0 || a == b));
        let filled = fill(&eroded, w, h);
        // logic/02 lakes: no interior pit after the fill.
        for (x, y) in (1..h - 1).flat_map(|y| (1..w - 1).map(move |x| (x, y))) {
            let here = filled[(y * w + x) as usize];
            assert!(
                NEIGHBOURS
                    .iter()
                    .any(|(dx, dy)| filled[((y + dy) * w + x + dx) as usize] < here),
                "pit at {x},{y}"
            );
        }
        let mut plane: Vec<i32> = (0..w * h)
            .map(|i| 2_000_000 - 12_000 * (i % w) - 8_000 * (i / w))
            .collect();
        let flat = plane.clone();
        erode_continent(&mut plane, w, h);
        assert_eq!(plane, flat, "a plane has no curvature to diffuse");
        crate::golden::check(
            "cont_erode",
            [case("eroded", &eroded), case("filled", &filled)],
        );
    }
}
