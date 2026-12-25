//! Glacial trough lakes (logic/02 §fine-formation glacial lakes, goal 12).
//!
//! Large valley glaciers of the last glacial maximum overdeepened their
//! troughs behind their terminal moraines; after the ice left, those basins
//! became long lakes such as Como, Garda or Te Anau. On the final drained
//! lattice this pass:
//!
//! 1. accumulates ice area from cells above a glacial-era equilibrium-line
//!    altitude (ELA) along the drainage;
//! 2. places each glacier terminus where the ice area first falls below an
//!    accumulation-area ratio of 0.6 of the catchment;
//! 3. for glaciers with at least [`MIN_ICE_KM2`] of ice, carves a U-shaped
//!    overdeepened basin upstream of the terminus and a moraine lip across
//!    the valley just below it.
//!
//! The basins are deliberately closed. The shared annual water balance
//! decides whether each holds a lake, and where it spills.

use super::drainage::{largest_donor, open_sea_flags, receiver_index, steepest, upstream_sum};
use super::lattice::{alloc, window, Lattice};
use super::FormationError;

/// Glacial-maximum equilibrium-line altitude, millimetres.
pub const GLACIAL_ELA_MM: i32 = 1_900_000;
/// Minimum ice area for an overdeepened trough lake, km².
pub const MIN_ICE_KM2: u64 = 10;
/// Accumulation-area ratio, thousandths.
const AAR_PERMILLE: u64 = 600;
/// A terminus this close to sea level is tidewater (fjord, no lip), mm.
const TIDEWATER_MM: i64 = 30_000;
/// Moraine height above the terminus, millimetres.
const MORAINE_MM: i64 = 15_000;

/// Carves trough-lake basins. Returns each land-terminating trough's sink:
/// its lowest carved cell, in absolute micrometres.
///
/// # Errors
/// Allocation failure.
pub fn trough_lakes(g: &mut Lattice) -> Result<Vec<(i64, i64)>, FormationError> {
    trough_lakes_recipe(g, false)
}

/// [`trough_lakes`]; with `v9` (recipe 9, review 3.1-2) the trough floor
/// follows the pre-glacial valley profile, overdeepened by the trough depth,
/// instead of a flat slot hung from the moraine lip for up to 30 km, and the
/// cross-section rises from that floor to the highest ground of each
/// cross-section (`min(z, floor + (r/R)² (top − floor))`), so the trough
/// meets the valley sides without a wall at its rim.
///
/// # Errors
/// Allocation failure.
pub fn trough_lakes_recipe(g: &mut Lattice, v9: bool) -> Result<Vec<(i64, i64)>, FormationError> {
    let (w, h) = (g.width, g.height);
    let n = w * h;
    let d_m = g.spacing_um / 1_000_000;
    // Cell area in square millimetres: 39.0625 m cells are 1525.88 m², and
    // truncating that to whole m² at coarser test spacings would be fine,
    // but keep full precision so the ice threshold is exact.
    let cell_mm2 = u64::try_from((g.spacing_um / 1000) * (g.spacing_um / 1000))
        .map_err(|_| FormationError::ArithmeticOverflow)?
        .max(1);
    let mut flags: Vec<u8> = alloc(n)?;
    open_sea_flags(&g.z, w, h, &mut flags);
    let (rcv, order) = steepest(&g.z, w, h, &flags)?;
    drop(flags);
    let area = upstream_sum(&rcv, w, h, &order, |_| 1)?;
    let ice = upstream_sum(&rcv, w, h, &order, |i| u32::from(g.z[i] > GLACIAL_ELA_MM))?;
    drop(order);
    let z = &g.z;
    let glaciated = |i: usize| {
        z[i] > 0 && ice[i] > 0 && u64::from(ice[i]) * 1000 >= u64::from(area[i]) * AAR_PERMILLE
    };
    let min_ice_cells = MIN_ICE_KM2 * 1_000_000_000_000 / cell_mm2;
    // Termini: the last glaciated cell before the flow leaves the glacier.
    let mut termini = Vec::new();
    for i in 0..n {
        let r = receiver_index(i, w, h, rcv[i]);
        if r != i && glaciated(i) && !glaciated(r) && u64::from(ice[i]) >= min_ice_cells {
            termini.push(i);
        }
    }
    let mut sinks = Vec::new();
    for &t in &termini {
        let ice_m2 = u64::from(ice[t]) * cell_mm2 / 1_000_000;
        let ice_km2 = ice_m2 / 1_000_000;
        let root_km = ice_km2.max(1).isqrt();
        let length_m = i64::try_from((ice_m2.isqrt() * 4 / 5).min(30_000)).unwrap_or(30_000);
        let depth_mm = (20_000 + 5_000 * i64::try_from(root_km).unwrap_or(0)).min(200_000);
        let half_width_m = (150 + 40 * i64::try_from(root_km).unwrap_or(0)).min(2_000);
        let lip = i64::from(g.z[t]) + MORAINE_MM;
        // Trunk: follow the largest-area donor upstream from the terminus.
        let mut path = vec![t];
        let mut cur = t;
        while (path.len() as i64) * d_m < length_m {
            let Some((donor, _)) = largest_donor(cur, w, h, &rcv, &area) else {
                break;
            };
            path.push(donor);
            cur = donor;
        }
        let m = path.len() as i64;
        if m < 8 {
            continue;
        }
        let radius = (half_width_m / d_m.max(1)).max(1);
        if v9 {
            carve_profiled(g, &path, radius, depth_mm);
        } else {
            carve_slot(g, &path, radius, (lip, depth_mm));
        }
        // The trough's sink: its lowest carved cell (lake bed or fjord floor),
        // protected from the drainage guarantees that run after carving.
        if let Some(&low) = path.iter().min_by_key(|&&p| (g.z[p], p)) {
            sinks.push((
                (low % w) as i64 * g.spacing_um,
                (low / w) as i64 * g.spacing_um,
            ));
        }
        // Tidewater glaciers leave fjords: no moraine lip, the trough floods.
        if lip - MORAINE_MM < TIDEWATER_MM {
            continue;
        }
        // Moraine lip across the valley just below the terminus.
        let below = receiver_index(t, w, h, rcv[t]);
        for (j, _) in disc(w, h, below, (radius * 3 / 4).max(1)) {
            if g.z[j] > 0 && i64::from(g.z[j]) < lip {
                g.z[j] = i32::try_from(lip).unwrap_or(g.z[j]);
            }
        }
    }
    Ok(sinks)
}

/// Recipes 6-8 trough carve: a floor `lip − depth·along·across` hung from
/// the moraine lip (review 3.1-2 keeps it for those recipes).
fn carve_slot(g: &mut Lattice, path: &[usize], radius: i64, (lip, depth_mm): (i64, i64)) {
    let (w, h) = (g.width, g.height);
    let m = path.len() as i64;
    for (k, &p) in path.iter().enumerate() {
        let along = along_permille(k, m);
        for (j, r2) in disc(w, h, p, radius) {
            // U-shaped cross-section: flat floor, walls near the edge.
            let across = 1000 - r2 * r2 * 1000 / (radius * radius * radius * radius);
            let floor = lip - depth_mm * along / 1000 * across / 1000;
            if i64::from(g.z[j]) > floor && g.z[j] > 0 {
                g.z[j] = i32::try_from(floor).unwrap_or(g.z[j]);
            }
        }
    }
}

/// Along-valley shape of a trough at position `k` of `m`, thousandths: ramps
/// in over the first 15% (behind the lip) and out over the last 40%
/// (towards the glacier head).
fn along_permille(k: usize, m: i64) -> i64 {
    let s = k as i64;
    let ramp_in = (s * 1000 / (m * 15 / 100).max(1)).min(1000);
    let ramp_out = ((m - s) * 1000 / (m * 40 / 100).max(1)).min(1000);
    ramp_in.min(ramp_out)
}

/// Cells of the disc of `radius` cells around `p`, with their squared
/// distance in cells, inside the lattice's one-cell margin.
fn disc(w: usize, h: usize, p: usize, radius: i64) -> impl Iterator<Item = (usize, i64)> {
    window((w, h), ((p % w) as i64, (p / w) as i64), radius, 1)
        .map(|(j, dx, dy)| (j, dx * dx + dy * dy))
        .filter(move |&(_, r2)| r2 <= radius * radius)
}

/// Recipe-9 trough carve (see [`trough_lakes_recipe`]).
fn carve_profiled(g: &mut Lattice, path: &[usize], radius: i64, depth_mm: i64) {
    let (w, h) = (g.width, g.height);
    let m = path.len() as i64;
    // The pre-glacial valley floor and each cross-section's top, read
    // before this trough lowers anything.
    let bed: Vec<i64> = path.iter().map(|&p| i64::from(g.z[p])).collect();
    let top: Vec<i64> = path
        .iter()
        .map(|&p| {
            disc(w, h, p, radius)
                .map(|(j, _)| i64::from(g.z[j]))
                .max()
                .unwrap_or(0)
        })
        .collect();
    for (k, &p) in path.iter().enumerate() {
        let floor = bed[k] - depth_mm * along_permille(k, m) / 1000;
        let rise = (top[k] - floor).max(0);
        for (j, r2) in disc(w, h, p, radius) {
            let target = floor + rise * r2 / (radius * radius);
            if i64::from(g.z[j]) > target && g.z[j] > 0 {
                g.z[j] = i32::try_from(target).unwrap_or(g.z[j]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formation::tests::case;

    /// Review 3.1-2: recipe 9 meets the valley sides without walls.
    #[test]
    fn glacier_troughs_are_pinned() {
        // A 20 x 60 km valley with its head above the ELA.
        let (w, h) = (97, 241);
        let mut g = Lattice::new(w, h, 250_000_000).unwrap();
        for (i, z) in g.z.iter_mut().enumerate() {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            *z = if y as usize >= h - 3 {
                -50_000
            } else {
                3_600_000 - y * 16_000 + (x - 48).abs() * 30_000
            };
        }
        let cases = [false, true].map(|v9| {
            let mut t = g.clone();
            let sinks = trough_lakes_recipe(&mut t, v9).unwrap();
            assert!(!sinks.is_empty(), "no basin behind the lip");
            case(&format!("v9_{v9}"), &(sinks, t.z))
        });
        crate::golden::check("form_glacial", cases);
    }
}
