//! Lowland plains: river terraces, bluffs and flat interfluves (logic/02
//! §fine-formation terraces, goal 5).
//!
//! Every lowland cell is compared with the first river (at least
//! [`TERRACE_RIVER_KM2`]) it drains to. Its height above that river is
//! remapped by a monotone staircase:
//! - up to three **terrace treads** (more for larger rivers), each nearly
//!   flat, separated by short steep **risers**; the top riser is the valley
//!   **bluff**;
//! - above the bluff, the **interfluve plain** is compressed toward the
//!   bluff top, so plains between valleys are broadly flat.
//!
//! The map is strictly increasing in height above the river, so every cell
//! still drains downhill along its old path. The change is then smoothed
//! over ~80 m, which removes seams where neighbours drain to different
//! rivers; the final drainage guarantee fills the few hollows that leaves. Treads are
//! scaled by the floodplain depth `D = 2.5 m x (A/km²)^¼` (§floodplain), and
//! the whole transform fades with a lowland weight, so uplands and
//! mountains keep their valleys. The weight is the larger of the macro
//! lowland mask (§masks) and a local one: a river below 100 m (fading out
//! by 300 m) in ground whose 2.5 km height deviation is under 20 m (fading
//! out by 60 m). Hill country keeps its relief (goal 4).

use super::lattice::{alloc, blur_into, Lattice};
use super::level_noise::{turned, TURN_37};
use super::FormationError;
use crate::noise::value_noise;

/// Smallest river that carries terraces, km².
pub const TERRACE_RIVER_KM2: u64 = 20;
/// Terrace base above the river, in units of the floodplain depth D (Q8).
const BASE_D_Q8: i64 = 154; // 0.6 D
/// Terrace step height, D units (Q8).
const STEP_D_Q8: i64 = 384; // 1.5 D
/// Share of each step taken by its riser, Q12.
const RISER_Q12: i64 = 1_229; // 30%
/// Tread gradient kept from the original slope, Q12 (keeps drainage).
const TREAD_KEEP_Q12: i64 = 410; // 10%
/// Interfluve plain height kept above the bluff top at full lowland, Q12.
const PLAIN_KEEP_Q12: i64 = 1_843; // 45%
/// Local plain test: 2.5 km height deviation (m) where the local lowland
/// weight is full and where it has faded out.
const PLAIN_STD_M: (i64, i64) = (20, 60);
/// River height (m) where the local lowland weight is full / faded out.
const PLAIN_RIVER_M: (i64, i64) = (100, 300);
/// Local window radius, metres.
const PLAIN_RADIUS_M: i64 = 2_500;
/// Smoothing radius of the height change, metres.
const SMOOTH_M: i64 = 40;
/// Rivers below this height (drowned or at the shore) are left alone, mm.
const MIN_RIVER_MM: i32 = 250;

fn smooth_q12(t: i64) -> i64 {
    let t = t.clamp(0, 4_096);
    t * t / 4_096 * (3 * 4_096 - 2 * t) / 4_096
}

/// Terraced height above the river (mm) for original height `h` (mm),
/// floodplain depth `d` (mm) and `steps` terrace levels. Strictly
/// increasing in `h` and equal to it at `h <= base`.
#[must_use]
pub fn staircase(h: i64, d: i64, steps: i64) -> i64 {
    let base = d * BASE_D_Q8 / 256;
    let step = (d * STEP_D_Q8 / 256).max(1);
    if h <= base {
        return h;
    }
    let top = base + step * steps;
    if h >= top {
        return top + (h - top) * PLAIN_KEEP_Q12 / 4_096;
    }
    let u_q12 = (h - base) * 4_096 / step; // steps climbed, Q12
    let (k, frac) = (u_q12 / 4_096, u_q12 % 4_096);
    let riser_start = 4_096 - RISER_Q12;
    let s = if frac < riser_start {
        0
    } else {
        smooth_q12((frac - riser_start) * 4_096 / RISER_Q12)
    };
    let stair = k * 4_096 + s;
    let mapped = stair * (4_096 - TREAD_KEEP_Q12) / 4_096 + u_q12 * TREAD_KEEP_Q12 / 4_096;
    base + step * mapped / 4_096
}

/// Riser wander at world position `(xm, ym)` metres, −1000..=1000: two
/// rotated octaves of value noise (1.8 km and 700 m).
fn riser_wander(seed: u64, xm: i64, ym: i64) -> i64 {
    let (ax, ay) = turned(xm, ym, TURN_37);
    let v = i64::from(value_noise(seed ^ 0x7E44, ax, ay, 1_800)) * 2
        + i64::from(value_noise(seed ^ 0x7E45, ay, -ax, 700));
    (v * 1_000 / (2 * 32_768)).clamp(-1_000, 1_000)
}

/// Floodplain depth D (mm) for a catchment of `km2` km².
fn flood_depth_mm(km2: u64) -> i64 {
    let root4 = (km2.max(1) << 32).isqrt().isqrt(); // (A)^¼ in Q8
    2_500 * i64::try_from(root4).unwrap_or(0) / 256
}

/// Smoothing radius of the recipe-9 interfluve compression, metres.
const PLAIN_SMOOTH_M: i64 = 625;

/// Terraces valley sides and flattens interfluves on lowland ground.
/// `relief_q8` is the macro relief mask on `g`'s lattice (255 = 400 m).
/// Returns the number of cells changed. With `v9` (recipe 9, review 3.1-9) the interfluve
/// compression above the bluff is smoothed over `PLAIN_SMOOTH_M` rather
/// than ~80 m. It is measured against each cell's own river, so two cells
/// either side of a divide whose rivers lie at different heights are
/// compressed by different amounts: 55% of the river height difference,
/// a scarp along every divide. The terrace staircase itself keeps the
/// short smoothing.
///
/// # Errors
/// Allocation failure.
pub fn apply_recipe(
    g: &mut Lattice,
    relief_q8: &[u8],
    seed: u64,
    v9: bool,
) -> Result<usize, FormationError> {
    let (w, h) = (g.width, g.height);
    let n = w * h;
    let flow = super::flow::route(g)?;
    // Local height deviation over ~2.5 km (metres), for the plain test.
    let std_m: Vec<i32> = {
        let r = usize::try_from(PLAIN_RADIUS_M * 1_000_000 / g.spacing_um)
            .map_err(|_| FormationError::ArithmeticOverflow)?;
        let m: Vec<i32> = g.z.iter().map(|&z| z.max(0) / 1_000).collect();
        let sq: Vec<i32> = m.iter().map(|&v| v.saturating_mul(v)).collect();
        let (mut tmp, mut mean, mut mean_sq) = (alloc(n)?, alloc(n)?, alloc(n)?);
        blur_into(&m, w, h, r, &mut tmp, &mut mean);
        blur_into(&sq, w, h, r, &mut tmp, &mut mean_sq);
        mean.iter()
            .zip(&mean_sq)
            .map(|(&a, &b)| {
                let var = i64::from(b) - i64::from(a) * i64::from(a);
                i32::try_from(var.max(0).isqrt()).unwrap_or(i32::MAX)
            })
            .collect()
    };
    let min_cells = TERRACE_RIVER_KM2 * 1_000_000 / g.cell_m2();
    // First river downstream of every cell (downstream-first order).
    let mut chan: Vec<u32> = alloc(n)?;
    for &i in flow.order.iter().rev() {
        let i = i as usize;
        let r = flow.receiver(i, w, h);
        chan[i] = if u64::from(flow.area[i]) >= min_cells || r == i {
            i as u32
        } else {
            chan[r]
        };
    }
    let area = flow.area;
    let base = g.z.clone();
    let mut delta: Vec<i32> = alloc(n)?;
    // Recipe 9: the interfluve compression part of `delta`.
    let mut plain: Vec<i32> = if v9 { alloc(n)? } else { Vec::new() };
    for i in 0..n {
        let c = chan[i] as usize;
        if c == i || u64::from(area[c]) < min_cells || base[c] < MIN_RIVER_MM {
            continue;
        }
        // Lowland weight at the cell (256 = full lowland): macro relief
        // under 250 m, or a low river in locally flat ground.
        let rel_m = i64::from(relief_q8[i]) * 400 / 255;
        let macro_low = (256 - 256 * rel_m.min(250) / 250).clamp(0, 256);
        let ramp = |v: i64, (a, b): (i64, i64)| (256 * (b - v) / (b - a)).clamp(0, 256);
        let local_low = ramp(i64::from(std_m[i]), PLAIN_STD_M)
            * ramp(i64::from(base[c]) / 1_000, PLAIN_RIVER_M)
            / 256;
        let lowland = macro_low.max(local_low);
        let hand = i64::from(base[i]) - i64::from(base[c]);
        if lowland == 0 || hand <= 0 {
            continue;
        }
        let km2 = g.km2(area[c]);
        let steps = if km2 >= 1_000 {
            3
        } else if km2 >= 100 {
            2
        } else {
            1
        };
        let d = flood_depth_mm(km2);
        // Risers wander: the staircase is read at a height shifted by up to
        // ±0.3 steps with smooth noise (1.8 km and 700 m), so a riser is a
        // scalloped scarp cut by old meanders rather than a straight line
        // along the height contour of a planar valley side (seed-3 MICRO).
        let d_m = g.spacing_um / 1_000_000;
        let shift = d * STEP_D_Q8 / 256
            * riser_wander(seed, (i % w) as i64 * d_m, (i / w) as i64 * d_m)
            * 3
            / 10_000;
        let mapped = staircase(hand + shift, d, steps) - shift;
        delta[i] = i32::try_from((mapped - hand) * lowland / 256).unwrap_or(0);
        if v9 {
            let top = d * BASE_D_Q8 / 256 + (d * STEP_D_Q8 / 256).max(1) * steps;
            let above = (hand + shift - top).max(0);
            let squeeze = -above * (4_096 - PLAIN_KEEP_Q12) / 4_096 * lowland / 256;
            plain[i] = i32::try_from(squeeze).unwrap_or(0);
            delta[i] -= plain[i];
        }
    }
    drop(chan);
    drop(area);
    drop(std_m);
    // The remap is per river, so neighbours that drain to different rivers
    // step at their divide. Smoothing the change over ~80 m removes those
    // one-cell seams and softens risers into short bluffs; the final
    // drainage guarantee fills the few shallow hollows it leaves.
    let r = usize::try_from(SMOOTH_M * 1_000_000 / g.spacing_um)
        .unwrap_or(1)
        .max(1);
    let (mut tmp, mut smooth) = (alloc(n)?, alloc(n)?);
    blur_into(&delta, w, h, r, &mut tmp, &mut smooth);
    if v9 {
        let wide = usize::try_from(PLAIN_SMOOTH_M * 1_000_000 / g.spacing_um)
            .unwrap_or(1)
            .max(1);
        blur_into(&plain, w, h, wide, &mut tmp, &mut delta);
        for (s, &p) in smooth.iter_mut().zip(&delta) {
            *s += p;
        }
    }
    drop(tmp);
    let mut changed = 0;
    for ((z, &b), &dz) in g.z.iter_mut().zip(&base).zip(&smooth) {
        if dz == 0 || b <= 0 {
            continue;
        }
        // Land stays land: a terraced surface never drops below 0.3 m.
        let nz = (b + dz).max(b.min(300));
        if nz != *z {
            *z = nz;
            changed += 1;
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formation::tests::case;

    /// A 2.5 km valley side (1 degree) down to a river along x = 1, which
    /// drains to a sea along the south edge.
    fn valley_side(h: usize) -> Lattice {
        let w = 64;
        let mut g = Lattice::new(w, h, 39_062_500).unwrap();
        for (i, z) in g.z.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            let bed = 5_000 + (h - y) as i32 * 20;
            *z = match x {
                _ if y == h - 1 => -1_000,
                0 => 500_000,
                1 => bed,
                _ => bed + (x as i32 - 1) * 700 + 100,
            };
        }
        g
    }

    /// Two lowland valleys 28-50 m apart in height, meeting at a divide.
    fn valleys_at_two_heights() -> Lattice {
        let (w, h) = (512, 256);
        let mut g = Lattice::new(w, h, 39_062_500).unwrap();
        for (i, z) in g.z.iter_mut().enumerate() {
            let (x, y) = (i % w, (i / w) as i64);
            let run = (w - 1 - x) as i64;
            let a = 2_000 + 10 * run + 300 * (y - 40).abs();
            let b = 30_000 + 40 * run + 300 * (y - 216).abs();
            *z = if x + 1 == w {
                -5_000
            } else {
                i32::try_from(a.min(b)).unwrap()
            };
        }
        g
    }

    #[test]
    fn terraces_are_pinned() {
        let d = 8_000;
        let steps: Vec<i64> = (0..800).map(|h| staircase(h * 250, d, 3)).collect();
        assert!(steps.windows(2).all(|p| p[1] > p[0]));
        assert_eq!(staircase(2_000, d, 3), 2_000, "the floodplain is untouched");

        let run = |name: &str, mut g: Lattice, seed: u64, v9: bool| {
            let relief = vec![0; g.z.len()];
            let n = apply_recipe(&mut g, &relief, seed, v9).unwrap();
            case(name, &(n, g.z))
        };
        crate::golden::check(
            "form_terrace",
            [
                case("staircase", &steps),
                run("side", valley_side(400), 5, false),
                run("long_side", valley_side(420), 11, false),
                run("divide_v7", valleys_at_two_heights(), 5, false),
                // Review 3.1-9: no scarp along the divide.
                run("divide_v9", valleys_at_two_heights(), 5, true),
            ],
        );
    }
}
