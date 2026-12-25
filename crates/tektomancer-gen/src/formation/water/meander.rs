//! Free meanders and oxbow lakes (logic/02 §world-water meanders, goal 9).
//!
//! On alluvial valley floors whose slope lies below the Leopold–Wolman
//! braiding threshold, the channel follows a Kinoshita (skewed
//! sine-generated) curve: its heading oscillates as `ω cos φ` about the
//! valley axis, with `ω` set by the target sinuosity `1/J0(ω)`. Sinuosity
//! rises as the slope falls, `S = 1 + 1.2 (1 - r)²` with `r` the slope over
//! the braiding threshold, and the bends are limited to the valley floor.
//! The valley wavelength is `11 × width`, never below 800 m: the world
//! layer cannot resolve shorter bends. The new course is carved one
//! bankfull depth (at least 1.2 m) into the floor, graded monotonically
//! downstream. Some bends leave a cutoff loop: a crescent carved into the
//! floor beside the belt whose lowest point is a protected sink, so the
//! annual water balance decides whether it holds an oxbow lake.

use tektomancer_core::DischargeMilli;

use super::super::lattice::Lattice;
use super::geom::{
    carve_disc, cos_q14, hash3, length, m_to_q8, node_q8, nodes_around, noise_1d, pick, rotate,
    sin_q14, CELL_Q8, ONE_Q14, TURN,
};
use super::network::{floor_width, Stream};
use super::{nominal_discharge, WaterFeatures};

/// Streams below this catchment keep their course, km².
pub const MEANDER_MIN_KM2: u64 = 80;
/// Shortest valley wavelength the 100 m world layer resolves, metres.
pub const MIN_WAVELENGTH_M: i64 = 800;
/// Height above the bed that still counts as valley floor, millimetres.
pub const FLOOR_RISE_MM: i64 = 1_500;
/// Deepest lateral cut a migrating meander belt makes into its valley
/// sides, millimetres: the belt is planed to a floodplain, leaving bluffs.
pub const BELT_CUT_MM: i64 = 4_000;
/// Cross-valley rise of a planed floodplain away from its axis, ‰.
pub const FLOODPLAIN_TILT_PERMILLE: i64 = 3;
/// Belt margin beyond the bends and channel, thousandths of a wavelength.
pub const BELT_MARGIN_PERMILLE: i64 = 200;
/// Oxbows need a floor at least this far above sea level, millimetres, so
/// a loop never opens to the sea across a delta plain.
pub const OXBOW_MIN_FLOOR_MM: i64 = 1_500;
/// Least carve depth of a meandering channel, millimetres.
pub const MIN_DEPTH_MM: i64 = 1_200;
/// Sinuosity (‰) to heading amplitude (Q16 turns) of a sine-generated
/// curve, from `S = 1 / J0(ω)`.
const OMEGA: [(i64, i64); 11] = [
    (1_000, 0),
    (1_050, 4_580),
    (1_100, 6_363),
    (1_200, 8_704),
    (1_300, 10_334),
    (1_400, 11_591),
    (1_500, 12_610),
    (1_700, 14_188),
    (2_000, 15_866),
    (2_300, 17_065),
    (2_600, 17_973),
];

fn omega_for(s_permille: i64) -> i64 {
    let s = s_permille.clamp(1_000, 2_600);
    for w in OMEGA.windows(2) {
        let ((s0, o0), (s1, o1)) = (w[0], w[1]);
        if s <= s1 {
            return o0 + (o1 - o0) * (s - s0) / (s1 - s0);
        }
    }
    OMEGA[OMEGA.len() - 1].1
}

/// Target sinuosity (‰) for a valley slope and nominal discharge.
#[must_use]
pub fn target_sinuosity(slope_ppm: i64, q: DischargeMilli) -> i64 {
    let threshold = i64::from(tektomancer_core::water::braiding_slope_ppm(q)).max(1);
    let r = (slope_ppm * 1000 / threshold).min(1000);
    1_000 + 1_200 * (1000 - r) * (1000 - r) / 1_000_000
}

/// Per-position meander plan of one stream.
pub(super) struct Plan {
    /// Heading amplitude, Q16 turns (0 outside meandering reaches).
    pub(super) omega: Vec<i64>,
    /// Valley wavelength, Q8.
    pub(super) lambda: Vec<i64>,
    /// Target sinuosity, ‰.
    pub(super) sinuosity: Vec<i64>,
    /// Lateral offset of the floor middle from the centreline, Q8.
    pub(super) shift: Vec<i64>,
    /// Half-width of the floor available to the belt, Q8.
    pub(super) room: Vec<i64>,
    /// Lateral bend amplitude after the room limit, Q8.
    pub(super) amp: Vec<i64>,
}

fn plan(g: &Lattice, s: &Stream, area: &[u32], seed: u64) -> Plan {
    let m = s.cells.len();
    let half = usize::try_from(m_to_q8(g, 1_000) / CELL_Q8)
        .unwrap_or(1)
        .max(1);
    let mut p = Plan {
        omega: vec![0; m],
        lambda: vec![0; m],
        sinuosity: vec![1_000; m],
        shift: vec![0; m],
        room: vec![0; m],
        amp: vec![0; m],
    };
    // Slow ±20% variation of the wavelength along the stream (3 km).
    let knot = m_to_q8(g, 3_000).max(1);
    let jitter = |k: usize| {
        let (v, f) = (s.along[k] / knot, s.along[k] % knot * 1000 / knot);
        let a = pick(hash3(seed, v, 11), 400) as i64;
        let b = pick(hash3(seed, v + 1, 11), 400) as i64;
        800 + (a * (1000 - f) + b * f) / 1000
    };
    let mut last_floor = (0, 0);
    for k in 0..m {
        let km2 = g.km2(area[s.cells[k]]);
        let q = nominal_discharge(km2);
        let w_m = i64::from(tektomancer_core::hydrology::channel_width_dm(q).unwrap_or(0)) / 10;
        p.lambda[k] = m_to_q8(g, (11 * w_m).max(MIN_WAVELENGTH_M)) * jitter(k) / 1000;
        if km2 < MEANDER_MIN_KM2 {
            continue;
        }
        p.sinuosity[k] = target_sinuosity(s.slope_ppm(g, k, half), q);
        if k % 4 == 0 {
            last_floor = floor_width(g, s, k, FLOOR_RISE_MM + BELT_CUT_MM, m_to_q8(g, 3_000));
        }
        let (l, r) = last_floor;
        p.shift[k] = (l - r) / 2;
        p.room[k] = (l + r) / 2;
    }
    // Smooth sinuosity and room over about one wavelength so bends change
    // gradually (box filter over the positions of ±λ/2).
    let smooth = |v: &[i64], radius: usize| -> Vec<i64> {
        let mut pre = vec![0_i64; m + 1];
        for k in 0..m {
            pre[k + 1] = pre[k] + v[k];
        }
        (0..m)
            .map(|k| {
                let (a, b) = (k.saturating_sub(radius), (k + radius + 1).min(m));
                (pre[b] - pre[a]) / (b - a) as i64
            })
            .collect()
    };
    let radius = usize::try_from(p.lambda[m / 2] / 2 / CELL_Q8)
        .unwrap_or(1)
        .max(1);
    p.sinuosity = smooth(&p.sinuosity, radius);
    p.room = smooth(&p.room, radius);
    p.shift = smooth(&p.shift, radius);
    for k in 0..m {
        let s_t = p.sinuosity[k];
        if s_t < 1_080 {
            continue;
        }
        let omega = omega_for(s_t);
        // Nominal lateral amplitude of a sine-generated curve: ω L / 2π.
        let amp =
            i128::from(omega) * i128::from(p.lambda[k]) * i128::from(s_t) / 1000 / i128::from(TURN);
        let r_c = channel_radius(g, s, area, k);
        // The belt needs the bends plus the channel plus a 0.2 λ margin.
        let room = i128::from((p.room[k] - r_c - p.lambda[k] * BELT_MARGIN_PERMILLE / 1000).max(0));
        let (scaled, amp) = if amp > room {
            (i128::from(omega) * room / amp.max(1), room)
        } else {
            (i128::from(omega), amp)
        };
        p.omega[k] = i64::try_from(scaled).unwrap_or(0);
        p.amp[k] = i64::try_from(amp).unwrap_or(0);
    }
    p
}

/// Planes the meander belt to a floodplain 0.3 m above the bed, rising 3‰
/// away from the belt axis:
/// nodes within the bends, channel and a 0.2 λ margin of the floor middle
/// that stand at most [`BELT_CUT_MM`] + [`FLOOR_RISE_MM`] above the bed.
/// The outer fifth blends back to the valley side, a soft bluff.
fn plane_belt(
    g: &mut Lattice,
    s: &Stream,
    area: &[u32],
    p: &Plan,
    (a, b): (usize, usize),
    beds: Option<&[i64]>,
) {
    let ramp = p.lambda[a] / 2;
    // Q8 distance to millimetres of rise at FLOODPLAIN_TILT_PERMILLE.
    let lateral = g.spacing_um / 1000 / CELL_Q8 * FLOODPLAIN_TILT_PERMILLE;
    for k in a..=b {
        let edge = (s.along[k] - s.along[a]).min(s.along[b] - s.along[k]);
        let taper = (edge * 1000 / ramp.max(1)).clamp(200, 1000);
        let half =
            (p.amp[k] + channel_radius(g, s, area, k) + p.lambda[k] * BELT_MARGIN_PERMILLE / 1000)
                * taper
                / 1000;
        let (t, c0) = (s.dir[k], s.centre[k]);
        let c = (
            c0.0 - t.1 * p.shift[k] / ONE_Q14,
            c0.1 + t.0 * p.shift[k] / ONE_Q14,
        );
        let floor = beds.map_or_else(|| s.bed(g, k), |beds| beds[k - a]) + 300;
        for (j, dx, dy) in nodes_around((g.width, g.height), c, half) {
            let d = length(dx, dy);
            if d > half {
                continue;
            }
            // The floodplain rises gently away from the belt axis, so it
            // drains to the river rather than into a cutoff crescent.
            let plain = floor + d * lateral / 1000;
            plane_node(g, j, plain, floor, d * 1000 / half.max(1));
        }
    }
}

/// Lowers node `j` to the floodplain height `plain` when it stands above it
/// and at most [`BELT_CUT_MM`] + [`FLOOR_RISE_MM`] above `floor`. Past 800 of
/// the 1,000 thousandths `out` from the middle of the plain, it blends back
/// to the old surface.
pub(super) fn plane_node(g: &mut Lattice, j: usize, plain: i64, floor: i64, out: i64) {
    let z = i64::from(g.z[j]);
    if z <= plain || z - floor > BELT_CUT_MM + FLOOR_RISE_MM {
        return;
    }
    let blend = ((out - 800).max(0) * 5).min(1000);
    g.z[j] = i32::try_from(plain + (z - plain) * blend / 1000).unwrap_or(g.z[j]);
}

/// Carve half-width of the channel at `k`: half the bankfull width, at
/// least 60 m so the 100 m samples always see it (Q8).
pub(super) fn channel_radius(g: &Lattice, s: &Stream, area: &[u32], k: usize) -> i64 {
    let km2 = g.km2(area[s.cells[k]]);
    let w_dm = tektomancer_core::hydrology::channel_width_dm(nominal_discharge(km2)).unwrap_or(0);
    m_to_q8(g, (i64::from(w_dm) / 20).max(60))
}

pub(super) fn carve_depth_mm(g: &Lattice, s: &Stream, area: &[u32], k: usize) -> i64 {
    let km2 = g.km2(area[s.cells[k]]);
    let d_cm = tektomancer_core::water::bankfull_depth_cm(nominal_discharge(km2)).unwrap_or(0);
    (i64::from(d_cm) * 10).max(MIN_DEPTH_MM)
}

/// Maximal index ranges where the plan meanders, at least 1.5 wavelengths
/// long and clear of the stream's last wavelength (its confluence).
fn spans(s: &Stream, p: &Plan) -> Vec<(usize, usize)> {
    let m = s.cells.len();
    let mut out = Vec::new();
    let mut k = 0;
    let end_guard = s.along[m - 1] - p.lambda[m - 1];
    while k < m {
        if p.omega[k] == 0 || s.along[k] > end_guard {
            k += 1;
            continue;
        }
        let a = k;
        while k < m && p.omega[k] > 0 && s.along[k] <= end_guard {
            k += 1;
        }
        let b = k - 1;
        if s.along[b] - s.along[a] >= p.lambda[a] * 3 / 2 {
            out.push((a, b));
        }
    }
    out
}

/// The bed of positions `a..=b` of `s` as it stands, made monotone
/// (never rising) downstream (recipe 9, review 3.1-8).
pub(super) fn bed_profile(g: &Lattice, s: &Stream, (a, b): (usize, usize)) -> Vec<i64> {
    let mut low = i64::MAX;
    (a..=b)
        .map(|k| {
            low = low.min(s.bed(g, k));
            low
        })
        .collect()
}

/// Applies meanders to every eligible stream and returns the planned
/// oxbow cutoffs, which [`carve_cutoffs`] carves after the channels have
/// been drained. `claimed` marks stream positions already shaped by another
/// pass. With `v9` (recipe 9, review 3.1-8) the belt and course are graded
/// to the bed as it stood before planing, the course's depth fades in over
/// the head ramp instead of starting with a knickpoint, and the run-on
/// below the span grades down to the old bed instead of running flat.
///
/// [`carve_cutoffs`]: super::oxbow::carve_cutoffs
pub fn apply(
    g: &mut Lattice,
    streams: &[Stream],
    area: &[u32],
    claimed: &mut [Vec<bool>],
    seed: u64,
    features: &mut WaterFeatures,
    v9: bool,
) -> Vec<super::oxbow::Cutoff> {
    let mut cutoffs = Vec::new();
    for (si, s) in streams.iter().enumerate() {
        let p = plan(g, s, area, hash3(seed, si as i64, 1));
        for (a, b) in spans(s, &p) {
            if claimed[si][a..=b].iter().any(|&c| c) {
                continue;
            }
            let curve = integrate(s, &p, a, b, hash3(seed, si as i64, a as i64));
            if curve.len() < 4 {
                continue;
            }
            let beds = v9.then(|| bed_profile(g, s, (a, b)));
            plane_belt(g, s, area, &p, (a, b), beds.as_deref());
            match &beds {
                Some(beds) => carve_course_graded(g, s, area, &curve, (a, b), (beds, p.lambda[a])),
                None => carve_course(g, s, area, &curve, a, b),
            }
            let valley = s.along[b] - s.along[a];
            let course: i64 = curve
                .windows(2)
                .map(|w| length(w[1].0 .0 - w[0].0 .0, w[1].0 .1 - w[0].0 .1))
                .sum();
            features.stats.meander_valley_q8 += valley;
            features.stats.meander_course_q8 += course;
            features.stats.meander_spans += 1;
            super::oxbow::plan(
                g,
                s,
                area,
                &p,
                &curve,
                (a, b),
                hash3(seed, si as i64, -(a as i64)),
                &mut cutoffs,
            );
            claimed[si][a..=b].iter_mut().for_each(|c| *c = true);
        }
    }
    cutoffs
}

/// Integrates the Kinoshita curve from `a` to `b`: points (Q8) with the
/// stream position each is nearest to.
fn integrate(s: &Stream, p: &Plan, a: usize, b: usize, seed: u64) -> Vec<((i64, i64), usize)> {
    let pts = |k: usize| s.centre[k];
    let mut pos = s.centre[a];
    let mut kk = a;
    let mut phase = pick(seed, TURN as u64) as i64;
    let skew = if seed & 1 == 0 { 1 } else { -1 };
    let ds = CELL_Q8 / 2;
    let mut out = vec![(pos, a)];
    let max_steps = usize::try_from((s.along[b] - s.along[a]) * 4 / ds).unwrap_or(0) + 64;
    let ramp_len = p.lambda[a] / 2;
    let mut travelled = 0_i64;
    for _ in 0..max_steps {
        // Nearest centreline position, searching a short window ahead.
        let d2 = |k: usize| {
            let (dx, dy) = (pos.0 - pts(k).0, pos.1 - pts(k).1);
            dx * dx + dy * dy
        };
        let hi = (kk + 24).min(b);
        let mut best = kk;
        for k in kk..=hi {
            if d2(k) < d2(best) {
                best = k;
            }
        }
        kk = best;
        if kk >= b {
            break;
        }
        let t = s.dir[kk];
        let n = (-t.1, t.0);
        // Ends join the original course; the interior centres on the floor.
        let edge = (s.along[kk] - s.along[a]).min(s.along[b] - s.along[kk]);
        let ramp = (edge * 1000 / ramp_len.max(1)).clamp(0, 1000);
        let reference = (
            pts(kk).0 + n.0 * p.shift[kk] / ONE_Q14 * ramp / 1000,
            pts(kk).1 + n.1 * p.shift[kk] / ONE_Q14 * ramp / 1000,
        );
        let e = ((pos.0 - reference.0) * n.0 + (pos.1 - reference.1) * n.1) / ONE_Q14;
        let arc = (p.lambda[kk] * p.sinuosity[kk] / 1000).max(CELL_Q8);
        // Natural bends differ: amplitude varies ±28% over about 1.3 bends
        // and bend length ±25% over about 2 bends.
        let amp_mod = 1_000 + 280 * noise_1d(seed ^ 0xA1, 5, travelled, arc * 13 / 10) / 1_000;
        let len_mod = 1_000 + 250 * noise_1d(seed ^ 0xA2, 5, travelled, arc * 21 / 10) / 1_000;
        let omega = p.omega[kk] * ramp / 1000 * amp_mod / 1000;
        // Kinoshita: ω cos φ + ω³ (Js sin 3φ − Jf cos 3φ), Js = 1/12,
        // Jf = 1/64, with ω³ in turns: ω³ (2π)² / TURN². The skew term
        // leans the bends downstream (or upstream) like real loops.
        let w3 = i128::from(omega).pow(3) * 39_478 / 1000 / i128::from(TURN).pow(2);
        let w3 = i64::try_from(w3).unwrap_or(0);
        let kin = omega * cos_q14(phase) / ONE_Q14 + skew * w3 * sin_q14(3 * phase) / ONE_Q14 / 12
            - w3 * cos_q14(3 * phase) / ONE_Q14 / 64;
        let correct = e * TURN / (2 * arc);
        let theta = (kin - correct).clamp(-TURN * 3 / 10, TURN * 3 / 10);
        let h = rotate(t, theta);
        pos = (pos.0 + h.0 * ds / ONE_Q14, pos.1 + h.1 * ds / ONE_Q14);
        phase += ds * TURN / (arc * len_mod / 1000).max(1);
        travelled += ds;
        out.push((pos, kk));
    }
    out.push((s.centre[b], b));
    out
}

/// Carves the channel of stream position `k` at its own cell, down to `bed`.
fn carve_cell(g: &mut Lattice, s: &Stream, area: &[u32], k: usize, bed: i64) {
    let depth = carve_depth_mm(g, s, area, k);
    let radius = channel_radius(g, s, area, k);
    carve_disc(g, node_q8(s.cells[k], g.width), radius, bed, depth);
}

/// Carves the new course with a monotone bed one carve depth below the
/// floor, then runs the channel on at that level along the old course until
/// the old bed has fallen below it.
fn carve_course(
    g: &mut Lattice,
    s: &Stream,
    area: &[u32],
    curve: &[((i64, i64), usize)],
    a: usize,
    b: usize,
) {
    let total = curve.len().max(2) - 1;
    let (za, zb) = (s.bed(g, a), s.bed(g, b));
    let mut bed = i64::MAX;
    let beds: Vec<i64> = curve.iter().map(|&(_, k)| s.bed(g, k)).collect();
    for (i, &(p, k)) in curve.iter().enumerate() {
        let depth = carve_depth_mm(g, s, area, k);
        let lin = za + (zb - za) * i as i64 / total as i64;
        bed = bed.min(lin.min(beds[i]) - depth);
        carve_disc(g, p, channel_radius(g, s, area, k), bed, depth);
    }
    for k in b + 1..s.cells.len() {
        if s.bed(g, k) <= bed || g.z[s.cells[k]] <= 0 {
            break;
        }
        carve_cell(g, s, area, k, bed);
    }
}

/// Recipe-9 course carve (see [`apply`]): `beds` is the span's bed before
/// planing (monotone), `lambda` the span's wavelength, whose half is the
/// head ramp.
fn carve_course_graded(
    g: &mut Lattice,
    s: &Stream,
    area: &[u32],
    curve: &[((i64, i64), usize)],
    (a, b): (usize, usize),
    (beds, lambda): (&[i64], i64),
) {
    let total = curve.len().max(2) - 1;
    let (za, zb) = (beds[0], beds[b - a]);
    let ramp = (lambda / 2).max(CELL_Q8);
    let mut bed = i64::MAX;
    for (i, &(p, k)) in curve.iter().enumerate() {
        let fade = ((s.along[k] - s.along[a]) * 1_000 / ramp).clamp(0, 1_000);
        let depth = carve_depth_mm(g, s, area, k) * fade / 1_000;
        let lin = za + (zb - za) * i as i64 / total as i64;
        bed = bed.min(lin.min(beds[k - a]) - depth);
        carve_disc(g, p, channel_radius(g, s, area, k), bed, depth.max(1));
    }
    // Run on below the span until the old bed falls below the channel,
    // grading down to it rather than running flat.
    let end = (b + 1..s.cells.len())
        .find(|&k| s.bed(g, k) <= bed || g.z[s.cells[k]] <= 0)
        .unwrap_or(s.cells.len());
    if end <= b + 1 {
        return;
    }
    // A run-on that reaches the coast before the old bed falls below it
    // keeps its level: grading it to the sea would cut a gorge.
    let target = if end < s.cells.len() && g.z[s.cells[end]] > 0 {
        s.bed(g, end).min(bed)
    } else {
        bed
    };
    let span = (end - b) as i64;
    for k in b + 1..end {
        let level = bed - (bed - target) * (k - b) as i64 / span;
        carve_cell(g, s, area, k, level);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formation::tests::case;

    #[test]
    fn sinuosity_rises_as_slope_falls() {
        let q = DischargeMilli::new(5_000);
        // Above the braiding threshold there are no meanders.
        assert_eq!(target_sinuosity(4_000, q), 1_000);
        let table: Vec<_> = [4_000, 1_000, 500, 100, 1]
            .map(|slope| {
                let s = target_sinuosity(slope, q);
                (s, omega_for(s))
            })
            .into();
        crate::golden::check("form_meander", [case("sinuosity", &table)]);
    }
}
