//! Drainage guarantee for downstream point-sampled lattices
//! (logic/02 §fine-formation sampled drainage).
//!
//! The 100 m prepared bed is a bilinear point sample of the fine field. A
//! drained 39 m valley floor narrower than the sample spacing can fall
//! between samples and leave a closed one-cell depression, which the
//! water balance would publish as a speckle lake. This pass samples the
//! lattice exactly as `tektomancer_core` does, fills it, and raises the four fine
//! support nodes of every filled sample until the sampled lattice drains.

use rayon::prelude::*;
use tektomancer_core::fixed::round_ratio;

use super::drainage::{fill, open_sea_flags, open_sea_flags_d8, FIXED};
use super::grading::fill_graded;
use super::lattice::{alloc, Lattice};
use super::{FormationError, SinkTest};

/// Deficit from which a filled sample is treated as a pocket and its whole
/// footprint levelled, millimetres.
const POCKET_MM: i32 = 500;

/// Bilinear sample identical to `tektomancer_core::TerrainField::sample` for a
/// lattice with origin 0 (round half away from zero, clamped to corners).
pub(crate) fn sample(g: &Lattice, x_um: i128, y_um: i128) -> i32 {
    let s = i128::from(g.spacing_um);
    let x = (x_um / s).min(g.width as i128 - 2);
    let y = (y_um / s).min(g.height as i128 - 2);
    let (fx, fy) = (x_um - x * s, y_um - y * s);
    let (xi, yi) = (x as usize, y as usize);
    let at = |dx: usize, dy: usize| i128::from(g.z[(yi + dy) * g.width + xi + dx]);
    let raw = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
    let n = raw[0] * (s - fx) * (s - fy)
        + raw[1] * fx * (s - fy)
        + raw[2] * (s - fx) * fy
        + raw[3] * fx * fy;
    let r = round_ratio(n, s * s);
    let lo = raw.iter().copied().min().unwrap_or(0);
    let hi = raw.iter().copied().max().unwrap_or(0);
    i32::try_from(r.clamp(lo, hi)).unwrap_or(0)
}

/// Size of the `spacing_um` lattice that point-samples `g`.
pub(super) fn sampled_size(g: &Lattice, spacing_um: i64) -> (usize, usize) {
    let side = |nodes: usize| ((nodes as i64 - 1) * g.spacing_um / spacing_um) as usize + 1;
    (side(g.width), side(g.height))
}

/// Makes the `spacing_um` point-sampled lattice of `g` free of closed
/// depressions over land. Returns the number of fine nodes raised.
/// Recipe 6: the sea is eight-connected and filled pockets are levelled
/// whole.
///
/// # Errors
/// Allocation failure.
pub fn drain_sampled(
    g: &mut Lattice,
    spacing_um: i64,
    basin: SinkTest<'_>,
) -> Result<usize, FormationError> {
    drain(g, spacing_um, basin, true, None)
}

/// [`drain_sampled`] as recipe 5 ran it: a four-connected sea, and only
/// the support nodes of a filled sample are raised.
///
/// # Errors
/// Allocation failure.
pub fn drain_sampled_v5(
    g: &mut Lattice,
    spacing_um: i64,
    basin: SinkTest<'_>,
) -> Result<usize, FormationError> {
    drain(g, spacing_um, basin, false, None)
}

/// Recipe 9 (review 3.1-7): alternates the fine-lattice fill and the
/// sampled pass until neither changes anything, so both the 39 m lattice
/// and its 100 m samples drain. Raising only the four support nodes of a
/// filled sample left closed fine pits behind them (4,253 land pits on
/// MICRO seed 42, 300 deeper than 100 mm); the fine fill that follows
/// grades those pits into the raised nodes. Both passes only raise, so
/// the alternation converges; the sampled pass runs last and stays the
/// authority. Returns the fine nodes the sampled passes raised.
///
/// # Errors
/// Allocation failure.
pub fn drain_fine_and_sampled(
    g: &mut Lattice,
    spacing_um: i64,
    basin: SinkTest<'_>,
    seed: u64,
) -> Result<usize, FormationError> {
    let n = g.z.len();
    let mut next: Vec<u32> = alloc(n)?;
    let mut closed: Vec<u8> = alloc(n)?;
    let mut total = 0;
    for round in 0..16_u64 {
        let flags = super::surface::sea_and_sinks(g, basin)?;
        fill_graded(
            &mut g.z,
            g.width,
            g.height,
            &flags,
            1,
            seed ^ (round << 24),
            &mut next,
            &mut closed,
        )?;
        let raised = drain(g, spacing_um, basin, true, Some(seed ^ (round << 32)))?;
        total += raised;
        if raised == 0 {
            break;
        }
    }
    Ok(total)
}

fn drain(
    g: &mut Lattice,
    spacing_um: i64,
    basin: SinkTest<'_>,
    v6: bool,
    grade: Option<u64>,
) -> Result<usize, FormationError> {
    let s = i128::from(spacing_um);
    let (w, h) = sampled_size(g, spacing_um);
    let n = w * h;
    let mut z: Vec<i32> = alloc(n)?;
    let mut filled: Vec<i32> = alloc(n)?;
    let mut flags: Vec<u8> = alloc(n)?;
    let mut next: Vec<u32> = alloc(n)?;
    let mut closed: Vec<u8> = alloc(n)?;
    let mut raised = 0;
    // Each round only raises nodes; at most a handful of rounds are needed
    // because a raise can only newly close a sample whose outlet it lifted.
    for _ in 0..64 {
        {
            let gref = &*g;
            z.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
                for (x, v) in row.iter_mut().enumerate() {
                    *v = sample(gref, x as i128 * s, y as i128 * s);
                }
            });
        }
        // The sea as the hydrology finds it: eight-connected (recipe 6).
        if v6 {
            open_sea_flags_d8(&z, w, h, &mut flags);
        } else {
            open_sea_flags(&z, w, h, &mut flags);
        }
        // Tectonic basins are deliberate closed depressions.
        flags.par_iter_mut().enumerate().for_each(|(i, f)| {
            let (x, y) = ((i % w) as i64 * spacing_um, (i / w) as i64 * spacing_um);
            if basin(x, y) {
                *f = FIXED;
            }
        });
        filled.copy_from_slice(&z);
        match grade {
            Some(seed) => fill_graded(&mut filled, w, h, &flags, 1, seed, &mut next, &mut closed)?,
            None => fill(&mut filled, w, h, &flags, 1, &mut next, &mut closed)?,
        }
        let mut changed = 0;
        let gs = i128::from(g.spacing_um);
        // Splat each filled sample's required raise onto its four support
        // nodes, keeping the largest raise per node, so every filled sample
        // rises by at least its deficit (plus rounding margin).
        let mut lift: Vec<(usize, i32)> = Vec::new();
        let mut level: Vec<(usize, i32)> = Vec::new();
        for i in 0..n {
            if filled[i] <= z[i] {
                continue;
            }
            let (px, py) = ((i % w) as i128 * s, (i / w) as i128 * s);
            let x = (px / gs).min(g.width as i128 - 2) as usize;
            let y = (py / gs).min(g.height as i128 - 2) as usize;
            let deficit = filled[i] - z[i] + 1;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                lift.push(((y + dy) * g.width + x + dx, deficit));
            }
            if v6 && deficit >= POCKET_MM {
                // A filled pocket (an enclosed lagoon, a closed hollow):
                // level every fine node nearer this sample than any other,
                // not only the four support nodes, or the render shows the
                // raised supports as a 100 m grid.
                let reach = s / 2;
                let lo = |p: i128| ((p - reach + gs - 1) / gs).max(0) as usize;
                let hi = |p: i128, len: usize| (((p + reach) / gs) as usize).min(len - 1);
                for fy in lo(py)..=hi(py, g.height) {
                    for fx in lo(px)..=hi(px, g.width) {
                        level.push((fy * g.width + fx, filled[i]));
                    }
                }
            }
        }
        lift.sort_unstable();
        let mut k = 0;
        while k < lift.len() {
            let (j, mut d) = lift[k];
            while k < lift.len() && lift[k].0 == j {
                d = d.max(lift[k].1);
                k += 1;
            }
            g.z[j] = g.z[j].saturating_add(d);
            changed += 1;
        }
        for &(j, l) in &level {
            g.z[j] = g.z[j].max(l);
        }
        raised += changed;
        if changed == 0 {
            return Ok(raised);
        }
    }
    Ok(raised)
}

#[cfg(test)]
mod tests {
    use super::super::drainage::neighbour;
    use super::*;
    use crate::formation::tests::case;

    /// Diagonal gullies the 100 m samples straddle, draining to x = 0.
    fn gully_field() -> Lattice {
        let w = 257;
        let mut g = Lattice::new(w, w, 39_062_500).unwrap();
        for (i, z) in g.z.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            let gully = if (x + y) % 7 == 0 { -900 } else { 0 };
            *z = if x == 0 {
                -10_000
            } else {
                5_000 + 40 * x as i32 + gully + 300 * ((x * y) % 5) as i32
            };
        }
        g
    }

    fn pits(z: &[i32], flags: &[u8], w: usize) -> usize {
        let h = z.len() / w;
        (0..w * h)
            .filter(|&i| {
                flags[i] == 0
                    && z[i] > 0
                    && !(0..8).any(|k| neighbour(i, w, h, k).is_some_and(|n| z[n] < z[i]))
            })
            .count()
    }

    /// A fine field whose nodes take their nearest sample's height: sea in
    /// the corner and a pool that a diagonal inlet may join to it.
    fn lagoon(link: bool) -> Lattice {
        let w = 129;
        let mut g = Lattice::new(w, w, 39_062_500).unwrap();
        for (i, z) in g.z.iter_mut().enumerate() {
            let sample = |v: usize| (v as i64 * 39_062_500 + 50_000_000) / 100_000_000;
            let (x, y) = (sample(i % w), sample(i / w));
            let pool = (5..=12).contains(&x) && (5..=12).contains(&y);
            *z = if link && (x, y) == (4, 4) {
                -500
            } else if (x <= 3 && y <= 3) || pool {
                -5_000
            } else {
                5_000
            };
        }
        g
    }

    #[test]
    fn drained_fields_are_pinned() {
        let dry = |_, _| false;
        let mut sampled = gully_field();
        drain_sampled(&mut sampled, 100_000_000, &dry).unwrap();
        let mut both = gully_field();
        drain_fine_and_sampled(&mut both, 100_000_000, &dry, 9).unwrap();
        // Review 3.1-7: recipe 9 leaves no fine pit behind the sampled pass.
        let flags = crate::formation::surface::sea_and_sinks(&both, &dry).unwrap();
        assert_eq!(pits(&both.z, &flags, 257), 0);

        // The hydrology's sea is eight-connected, recipe 5's four.
        let at = |g: &Lattice| sample(g, 800_000_000, 800_000_000);
        let mut joined = lagoon(true);
        drain_sampled(&mut joined, 100_000_000, &dry).unwrap();
        let mut joined_v5 = lagoon(true);
        drain_sampled_v5(&mut joined_v5, 100_000_000, &dry).unwrap();
        assert!(at(&joined) <= -4_000 && at(&joined_v5) > -4_000);
        let mut pocket = lagoon(false);
        drain_sampled(&mut pocket, 100_000_000, &dry).unwrap();
        assert!(at(&pocket) >= 0, "an enclosed pocket is filled");
        crate::golden::check(
            "form_sampled",
            [
                case("gullies", &sampled.z),
                case("gullies_fine_v9", &both.z),
                case("lagoon", &joined.z),
                case("lagoon_v5", &joined_v5.z),
                case("pocket", &pocket.z),
            ],
        );
    }
}
