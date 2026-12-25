//! Post-lowstand estuarine infill (logic/02 §fine-formation drowned coasts).
//!
//! Formation grades valleys to a glacial lowstand; returning the sea to 0
//! drowns them. In nature most drowned valleys were back-filled by sediment
//! during the Holocene, leaving open rias and bays only near the coast and
//! longer ones on steep, sediment-poor coasts. Cells flooded further inland
//! than a relief-dependent limit become a flat alluvial floor just above sea
//! level that grades seaward, so rivers resume there.

use rayon::prelude::*;

use super::distance::chamfer_m;
use super::lattice::{alloc, blur_into, window, Lattice};
use super::water::geom::length;
use super::FormationError;

/// Open-water reach inland of the macro coast on low coasts, metres.
pub const RIA_LOW_M: i64 = 1_500;
/// Additional reach on fully mountainous coasts, metres.
pub const RIA_RELIEF_M: i64 = 6_000;
/// Infill surface: height at the reach limit and gradient seaward-to-inland.
const INFILL_BASE_MM: i64 = 300;
const INFILL_MM_PER_KM: i64 = 150;

/// Fills drowned valleys beyond the relief-dependent ria reach.
/// `macro_mm` is the macro surface and `relief_q8` the coastal relief mask
/// (256 = mountainous), both on `g`'s lattice. Returns cells infilled.
///
/// # Errors
/// Allocation failure.
pub fn infill(
    g: &mut Lattice,
    macro_mm: &[i32],
    relief_q8: &[u8],
) -> Result<usize, FormationError> {
    infill_recipe(g, macro_mm, relief_q8, false)
}

/// Recipe-9 infill gradient, mm per km (review 3.1-11): 3.9 mm per 39 m
/// cardinal step and 5.5 mm per diagonal step, both inside the flats'
/// [`super::flats::FLAT_DROP_MM`]. At 150 mm per km a diagonal step drops
/// 8.3 mm, so on coasts at 45° a quarter of the infill was not flagged as
/// flat and never regraded.
const INFILL_MM_PER_KM_V9: i64 = 100;

/// [`infill`] with the recipe-9 gradient when `v9`.
///
/// # Errors
/// Allocation failure.
pub fn infill_recipe(
    g: &mut Lattice,
    macro_mm: &[i32],
    relief_q8: &[u8],
    v9: bool,
) -> Result<usize, FormationError> {
    let per_km = if v9 {
        INFILL_MM_PER_KM_V9
    } else {
        INFILL_MM_PER_KM
    };
    let (w, h) = (g.width, g.height);
    let dist = chamfer_m(|i| macro_mm[i] <= 0, w, h, g.spacing_um / 1_000_000)?;
    let changed =
        g.z.par_iter_mut()
            .enumerate()
            .map(|(i, z)| {
                if *z > 0 || macro_mm[i] <= 0 {
                    return 0_usize;
                }
                let reach = RIA_LOW_M + RIA_RELIEF_M * i64::from(relief_q8[i]) / 256;
                let d = i64::from(dist[i]);
                if d <= reach {
                    return 0;
                }
                let nz = INFILL_BASE_MM + (d - reach) * per_km / 1000;
                *z = i32::try_from(nz).unwrap_or(i32::MAX);
                1
            })
            .sum();
    Ok(changed)
}

/// Minimum catchment for a delta, km².
pub const DELTA_MIN_KM2: u64 = 2_000;
/// Delta radius: 0.12 km per √km² of catchment, metres per √km².
const DELTA_M_PER_ROOT_KM2: i64 = 120;
/// Deltas build on shelves no deeper than this, millimetres.
const DELTA_SHELF_MM: i32 = 40_000;
/// Delta apex height above sea level, millimetres.
const DELTA_APEX_MM: i64 = 3_000;

/// Recipe-5 river-mouth deltas (logic/02 §fine-formation deltas, goal 10;
/// recipe 6 builds them in [`super::water::delta`]): where a
/// large river reaches the sea on a low, sediment-rich coast, a fan of low
/// alluvial land builds out over the shelf, opening seaward (±75°) along
/// the river's final flow direction. Mountain coasts keep open rias.
/// Returns the number of deltas built.
///
/// # Errors
/// Allocation failure.
pub fn deltas_v5(g: &mut Lattice, relief_q8: &[u8], seed: u64) -> Result<usize, FormationError> {
    use super::drainage::{largest_donor, open_sea_flags, receiver_index, steepest, upstream_sum};
    let (w, h) = (g.width, g.height);
    let n = w * h;
    let d_m = g.spacing_um / 1_000_000;
    let mut flags: Vec<u8> = alloc(n)?;
    open_sea_flags(&g.z, w, h, &mut flags);
    let (rcv, order) = steepest(&g.z, w, h, &flags)?;
    let area = upstream_sum(&rcv, w, h, &order, |_| 1)?;
    drop(order);
    let min_cells = DELTA_MIN_KM2 * 1_000_000 / g.cell_m2();
    let mut mouths = Vec::new();
    for i in 0..n {
        let r = receiver_index(i, w, h, rcv[i]);
        if r != i
            && g.z[i] > 0
            && g.z[r] <= 0
            && flags[r] != 0
            && u64::from(area[i]) >= min_cells
            && relief_q8[i] < 100
        {
            mouths.push(i);
        }
    }
    let mut built = 0;
    for &m in &mouths {
        // Seaward direction: from ~2 km upstream along the main donor path.
        let mut up = m;
        for _ in 0..(2_000 / d_m.max(1)) {
            match largest_donor(up, w, h, &rcv, &area) {
                Some((donor, _)) => up = donor,
                None => break,
            }
        }
        let (mx, my) = ((m % w) as i64, (m / w) as i64);
        let (dx, dy) = (mx - (up % w) as i64, my - (up / w) as i64);
        let dlen = length(dx, dy);
        if dlen == 0 {
            continue;
        }
        let radius_m = DELTA_M_PER_ROOT_KM2 * i64::try_from(g.km2(area[m]).isqrt()).unwrap_or(0);
        let radius = (radius_m / d_m.max(1)).max(4);
        for (j, ox, oy) in window((w, h), (mx, my), radius, 1) {
            if ox * ox + oy * oy > radius * radius {
                continue;
            }
            // Within ±75° of seaward: cos 75° ≈ 0.259 (Q12 1_060).
            let dist = length(ox, oy);
            if dist > 0 && (ox * dx + oy * dy) * 4096 < 1_060 * dist * dlen {
                continue;
            }
            if g.z[j] > 0 || g.z[j] < -DELTA_SHELF_MM {
                continue;
            }
            // Lobate edge: ±40% radius wobble from 1–2 km value noise.
            let (xm, ym) = (
                i32::try_from((mx + ox) * d_m).unwrap_or(0),
                i32::try_from((my + oy) * d_m).unwrap_or(0),
            );
            let wobble = i64::from(crate::noise::value_noise(seed, xm, ym, 1_500));
            let reach = radius * (4096 + wobble * 1_638 / 32_768) / 4096;
            if dist >= reach {
                continue;
            }
            let height = DELTA_APEX_MM * (reach - dist) / reach.max(1) + 200;
            g.z[j] = i32::try_from(height).unwrap_or(g.z[j]);
        }
        built += 1;
    }
    Ok(built)
}

/// Wave-reworked shore band: heights within this distance of sea level are
/// blended towards the local mean.
pub const SHORE_BAND_MM: i64 = 50_000;
/// Radius of the wave-rework mean, metres.
pub const SHORE_RADIUS_M: i64 = 625;

/// Wave reworking (logic/02 §fine-formation shore): cuts back small spurs
/// and fills small coves near sea level so shorelines keep their large bays
/// and headlands without a frill at every gully mouth. Returns cells changed.
///
/// # Errors
/// Allocation failure.
pub fn rework_shore(g: &mut Lattice, fixed_deep_mm: i32) -> Result<usize, FormationError> {
    rework(g, fixed_deep_mm, |_| 1_024)
}

/// Blends the shore band towards its local mean, at `reach_q10(i)` of full
/// strength. Returns cells changed.
fn rework(
    g: &mut Lattice,
    fixed_deep_mm: i32,
    reach_q10: impl Fn(usize) -> i64 + Sync,
) -> Result<usize, FormationError> {
    let (w, h) = (g.width, g.height);
    let r = usize::try_from((SHORE_RADIUS_M * 1_000_000 / g.spacing_um).max(1))
        .map_err(|_| FormationError::ArithmeticOverflow)?;
    let mut tmp: Vec<i32> = alloc(w * h)?;
    let mut mean: Vec<i32> = alloc(w * h)?;
    blur_into(&g.z, w, h, r, &mut tmp, &mut mean);
    drop(tmp);
    let changed =
        g.z.par_iter_mut()
            .zip(mean.par_iter())
            .enumerate()
            .map(|(i, (z, &m))| {
                let zi = i64::from(*z);
                if zi.abs() >= SHORE_BAND_MM || *z <= fixed_deep_mm {
                    return 0_usize;
                }
                let weight = (SHORE_BAND_MM - zi.abs()) * reach_q10(i) / 1_024;
                let nz = zi + (i64::from(m) - zi) * weight / SHORE_BAND_MM;
                // Never lift open water above sea level or sink land below it by
                // more than the rework itself implies: the sign may change, which
                // is exactly the spur cut-back / cove fill.
                *z = i32::try_from(nz).unwrap_or(*z);
                usize::from(nz != zi)
            })
            .sum();
    Ok(changed)
}

/// Recipe-9 wave rework reaches full strength this close to open sea,
/// metres.
pub const SHORE_REACH_FULL_M: i64 = 250;
/// ...and fades out by this distance, metres.
pub const SHORE_REACH_END_M: i64 = 1_250;

/// Recipe-9 wave reworking (review 3.1-5): [`rework_shore`] weighted by
/// distance to the open sea, full within [`SHORE_REACH_FULL_M`] and fading
/// out by [`SHORE_REACH_END_M`]. Waves rework the shore, not every cell
/// within 50 m of sea level: the unweighted rework also blended inland
/// valleys and lowland basins toward a 625 m mean (an inland valley at
/// 17-25 m lost 57% of its depth). Returns cells changed.
///
/// # Errors
/// Allocation failure.
pub fn rework_shore_near(g: &mut Lattice, fixed_deep_mm: i32) -> Result<usize, FormationError> {
    let (w, h) = (g.width, g.height);
    let dist = {
        let mut flags: Vec<u8> = alloc(w * h)?;
        super::drainage::open_sea_flags_d8(&g.z, w, h, &mut flags);
        chamfer_m(
            |i| flags[i] != 0 && g.z[i] <= 0,
            w,
            h,
            g.spacing_um / 1_000_000,
        )?
    };
    let span = SHORE_REACH_END_M - SHORE_REACH_FULL_M;
    rework(g, fixed_deep_mm, |i| {
        (SHORE_REACH_END_M - i64::from(dist[i])).clamp(0, span) * 1_024 / span
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formation::tests::case;

    const LOWSTAND: i32 = super::super::LOWSTAND_MM;

    /// A coast at x = 20 rising to a 60 m plateau, with a valley 12 km
    /// inland whose floor lies at 17 m between 25 m banks.
    fn coast_with_inland_valley() -> Lattice {
        let (w, h) = (512, 64);
        let mut g = Lattice::new(w, h, 39_062_500).unwrap();
        for (i, z) in g.z.iter_mut().enumerate() {
            let x = (i % w) as i32;
            *z = if (316..324).contains(&x) {
                17_000
            } else if (300..340).contains(&x) {
                25_000
            } else if x < 20 {
                -20_000
            } else {
                ((x - 20) * 3_000).min(60_000)
            };
        }
        g
    }

    #[test]
    fn shore_rework_and_infill_are_pinned() {
        let mut old = coast_with_inland_valley();
        rework_shore(&mut old, -LOWSTAND).unwrap();
        let mut new = coast_with_inland_valley();
        rework_shore_near(&mut new, -LOWSTAND).unwrap();
        // Recipe 9 keeps the inland valley's 8 m.
        let w = new.width;
        assert_eq!(new.z[32 * w + 305] - new.z[32 * w + 320], 8_000);

        // Review 3.1-11: sea where x + y < 40, a 45 degree coast.
        let diagonal = |v9: bool| {
            let (w, h) = (256, 256);
            let macro_mm: Vec<i32> = (0..w * h)
                .map(|i| if i % w + i / w < 40 { -50_000 } else { 20_000 })
                .collect();
            let mut g = Lattice::new(w, h, 39_062_500).unwrap();
            for (z, &m) in g.z.iter_mut().zip(&macro_mm) {
                *z = if m < 0 { m } else { -5_000 };
            }
            infill_recipe(&mut g, &macro_mm, &vec![0; w * h], v9).unwrap();
            g.z
        };
        // A valley drowned from the coast at x = 10 to x = 200.
        let (w, h) = (256, 9);
        let mut ria = Lattice::new(w, h, 39_062_500).unwrap();
        let macro_mm: Vec<i32> = (0..w * h)
            .map(|i| if i % w < 10 { -50_000 } else { 20_000 })
            .collect();
        for (i, (z, &m)) in ria.z.iter_mut().zip(&macro_mm).enumerate() {
            *z = if i / w == 4 && i % w < 200 { -5_000 } else { m };
        }
        infill(&mut ria, &macro_mm, &vec![0; w * h]).unwrap();
        // The ria mouth stays open (1.5 km reach), inland it becomes land.
        assert!(ria.z[4 * w + 45] < 0 && ria.z[4 * w + 60] > 0);
        crate::golden::check(
            "form_coast",
            [
                case("rework_v7", &old.z),
                case("rework_v9", &new.z),
                case("diagonal_infill_v7", &diagonal(false)),
                case("diagonal_infill_v9", &diagonal(true)),
                case("ria", &ria.z),
            ],
        );
    }
}
