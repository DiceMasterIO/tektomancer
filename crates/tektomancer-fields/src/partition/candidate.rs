//! The cuts a region is offered, best first: along a road that crosses it,
//! between two land uses, and as its enclosure style draws them.

use super::context::{separation, Context};
use super::cut::Cut;
use super::guide::{fit, stretch};
use super::poly::{
    bbox, clip_region, dist, dot, extent, moments, perp, region_contains, rotate, sub, unit,
    Moments, P,
};
use super::split::{draw, Builder, MIN_AREA, MIN_WIDTH};
use crate::geom::s11;

/// Regions larger than this take their own grain, squares (20 ha).
const GRAIN_AREA: f64 = 81_920.0;

/// A candidate cut with the straight line standing in for it when
/// clipping the children's geometry.
pub(super) struct Candidate {
    pub cut: Cut,
    /// `Some((c, d1, d2))` for a kinked cut.
    kink: Option<(P, P, P)>,
    /// A point on and the direction of the stand-in line.
    pub line: (P, P),
    /// Whether the children must be field-shaped (not wedges).
    pub strict: bool,
    /// A road: it may meet the boundary at any angle (its end rays may not).
    pub road: bool,
}

impl Candidate {
    fn straight(c: P, d: P) -> Self {
        Self {
            cut: Cut::line(c, d),
            kink: None,
            line: (c, d),
            strict: true,
            road: false,
        }
    }

    /// The children's geometry: right side first, then left.
    pub fn children(&self, r: &[Vec<P>]) -> [Vec<Vec<P>>; 2] {
        match self.kink {
            Some((c, d1, d2)) => {
                let m = unit([d1[0] + d2[0], d1[1] + d2[1]]);
                let (back, ahead) = (clip_region(r, [-m[0], -m[1]], c), clip_region(r, m, c));
                let (n1, n2) = (perp(d1), perp(d2));
                let neg = |n: P| [-n[0], -n[1]];
                let mut right = clip_region(&back, neg(n1), c);
                right.extend(clip_region(&ahead, neg(n2), c));
                let mut left = clip_region(&back, n1, c);
                left.extend(clip_region(&ahead, n2, c));
                [right, left]
            }
            None => {
                let (c, d) = self.line;
                let n = perp(d);
                [clip_region(r, [-n[0], -n[1]], c), clip_region(r, n, c)]
            }
        }
    }
}

impl Builder<'_, '_> {
    /// Cuts to try, best first.
    pub(super) fn candidates(
        &self,
        region: &[Vec<P>],
        mo: &Moments,
        ctx: &Context,
        h: u64,
        (e1, l1, l2): (P, f64, f64),
        target: f64,
    ) -> Vec<Candidate> {
        let mut out = Vec::new();
        if mo.area > 1.5 * target && l1 > 100.0 {
            if let Some(g) = self.guide(region, mo, l1.min(l2)) {
                out.push(g);
            }
        }
        let (across, lengthwise) = frontage_axes(region, e1);
        let styled = self.styled(region, mo, ctx, h, (e1, l1, l2));
        if let (true, Some(first)) = (ctx.purity < 0.8 && ctx.samples.len() >= 8, styled.first()) {
            // A straight cut that separates the land use clearly better
            // than the style's own.
            let n = ctx.samples.len();
            let (base, _) = separation(&ctx.samples, |p| first.cut.side(p));
            let mut best: Option<(usize, Candidate)> = None;
            for d in [across, lengthwise] {
                for t in [0.3, 0.5, 0.7] {
                    let c = at_share(region, mo.centroid, d, t);
                    let cand = Candidate::straight(c, d);
                    let (score, sides) = separation(&ctx.samples, |p| cand.cut.side(p));
                    if sides[0].min(sides[1]) * 6 < n || score < base + (n / 12).max(2) {
                        continue;
                    }
                    if best.as_ref().is_none_or(|(s, _)| score > *s) {
                        best = Some((score, cand));
                    }
                }
            }
            out.extend(best.map(|(_, c)| c));
        }
        out.extend(styled);
        // Last resorts, square to the frontage and then along it; if both
        // would leave a wedge, the region stays one field.
        for d in [across, lengthwise] {
            let mut last = Candidate::straight(at_share(region, mo.centroid, d, 0.5), d);
            last.strict = false;
            out.push(last);
        }
        out
    }

    /// The cut the enclosure style draws.
    fn styled(
        &self,
        region: &[Vec<P>],
        mo: &Moments,
        ctx: &Context,
        h: u64,
        (e1, l1, l2): (P, f64, f64),
    ) -> Vec<Candidate> {
        let planned = ctx.ancient < 0.5;
        let (across, lengthwise) = frontage_axes(region, e1);
        let mut d = across;
        let contour = perp(ctx.grad);
        let (ca, cl) = (dot(across, contour).abs(), dot(lengthwise, contour).abs());
        // Boundaries follow the contours on a slope, where the region's own
        // sides allow (cos 35° ≈ 0.82).
        if ctx.slope > 0.035 && ca.max(cl) > 0.82 && draw(h, 2) < 0.8 {
            let best = if cl > ca { lengthwise } else { across };
            let (lo, hi) = extent(region, perp(best));
            if hi - lo >= 3.0 * MIN_WIDTH {
                d = best;
            }
        } else {
            // Old enclosure near the houses: long narrow closes.
            let near = ctx.settle_m < 700.0 && !planned;
            let p_long = if near { 0.3 } else { 0.12 };
            if l2 > 3.0 * MIN_WIDTH && l1 < 2.2 * l2 && draw(h, 3) < p_long {
                d = lengthwise;
            }
        }
        // Large regions (a block, its halves) take their own grain, which
        // their fields then follow; fields wobble about it a little.
        let wobble = match (mo.area > GRAIN_AREA, planned) {
            (true, false) => 0.6,
            (true, true) => 0.2,
            (false, false) => 0.18,
            (false, true) => 0.035,
        };
        let mut turn = wobble * s11(h ^ 0x4C);
        if planned {
            // Planned enclosure follows one surveyed bearing across a
            // parish (a 6 km field), whatever the older lanes do.
            let n = super::lattice::vnoise(self.seed, 0xBEA1, mo.centroid, 4_000.0);
            let bearing = std::f64::consts::FRAC_PI_4 * (1.6 * n).clamp(-1.0, 1.0);
            let quarter = std::f64::consts::FRAC_PI_2;
            let phi = tektomancer_ids::pmath::atan2(d[1], d[0]);
            let to = bearing + ((phi - bearing) / quarter).round() * quarter - phi;
            turn += to.clamp(-0.6, 0.6);
        }
        let t = if planned {
            0.42 + 0.16 * draw(h, 4)
        } else {
            0.3 + 0.4 * draw(h, 5)
        };
        let kinked = !planned && draw(h, 6) < 0.6;
        // A slight kink part-way along (4°–17°).
        let k = (0.07 + 0.23 * draw(h, 7)) * if draw(h, 8) < 0.5 { -1.0 } else { 1.0 };
        let shift = s11(h ^ 0x4D) * 0.25;
        // The full turn first; gentler ones where it would leave a wedge.
        [1.0, 0.5, 0.0]
            .into_iter()
            .map(|f| {
                let d = rotate(d, turn * f);
                let c = at_share(region, mo.centroid, d, t);
                if !kinked {
                    return Candidate::straight(c, d);
                }
                let (alo, ahi) = extent(region, d);
                let s = shift * (ahi - alo);
                let ck = [c[0] + d[0] * s, c[1] + d[1] * s];
                let (d1, d2) = (rotate(d, -k / 2.0), rotate(d, k / 2.0));
                Candidate {
                    cut: Cut::kinked(ck, d1, d2),
                    kink: Some((ck, d1, d2)),
                    line: (ck, d),
                    strict: true,
                    road: false,
                }
            })
            .collect()
    }

    /// A road crossing the region nearly straight, as a cut.
    fn guide(&self, region: &[Vec<P>], mo: &Moments, short: f64) -> Option<Candidate> {
        let b = bbox(region);
        let mut best: Option<(f64, P, Candidate)> = None;
        for g in self.guides {
            let gb = g.bbox;
            if gb[0] > b[2] || gb[2] < b[0] || gb[1] > b[3] || gb[3] < b[1] {
                continue;
            }
            let Some(st) = stretch(g, b, 8.0) else {
                continue;
            };
            let inside: Vec<P> = st
                .iter()
                .filter(|p| region_contains(region, **p))
                .copied()
                .collect();
            if inside.len() < 3 {
                continue;
            }
            let (first, last) = (inside[0], inside[inside.len() - 1]);
            let span = dist(last, first);
            if span < 0.5 * short {
                continue;
            }
            let (c, mut d, dev) = fit(&inside);
            if dev > 0.08 * span + 4.0 {
                continue;
            }
            if dot(d, sub(last, first)) < 0.0 {
                d = [-d[0], -d[1]];
            }
            let cand = Candidate {
                cut: Cut::along(&st),
                kink: None,
                line: (c, d),
                strict: false,
                road: true,
            };
            let kids = cand.children(region);
            let ok = kids
                .iter()
                .all(|k| moments(k, self.origin).area >= (0.12 * mo.area).max(2.0 * MIN_AREA));
            if !ok {
                continue;
            }
            let better = best.as_ref().is_none_or(|(s, bc, _)| {
                span > *s || (span == *s && (c[0], c[1]) < (bc[0], bc[1]))
            });
            if better {
                best = Some((span, c, cand));
            }
        }
        best.map(|(_, _, c)| c)
    }
}

/// The directions to cut a region across and lengthwise: square to its
/// longest straight side (its frontage on a lane or older boundary), so
/// new hedges meet old ones near right angles, as in real enclosure.
fn frontage_axes(region: &[Vec<P>], e1: P) -> (P, P) {
    // Edge length per 6° bin of direction (mod 180°), as doubled-angle
    // vectors so opposite edges agree.
    const BINS: usize = 30;
    let mut w = [0.0_f64; BINS];
    let mut v = [[0.0_f64; 2]; BINS];
    for piece in region {
        for (i, &a) in piece.iter().enumerate() {
            let b = piece[(i + 1) % piece.len()];
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len = tektomancer_ids::pmath::hypot(dx, dy);
            if len < 1e-6 {
                continue;
            }
            let ang = tektomancer_ids::pmath::atan2(dy, dx).rem_euclid(std::f64::consts::PI);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let k = ((ang / std::f64::consts::PI * BINS as f64) as usize).min(BINS - 1);
            let (s2, c2) = tektomancer_ids::pmath::sin_cos(2.0 * ang);
            w[k] += len;
            v[k] = [v[k][0] + c2 * len, v[k][1] + s2 * len];
        }
    }
    // The heaviest pair of neighbouring bins.
    let k = (0..BINS)
        .max_by(|&a, &b| {
            let s = |i: usize| w[i] + w[(i + 1) % BINS];
            s(a).total_cmp(&s(b)).then(b.cmp(&a))
        })
        .unwrap_or(0);
    let (a, b) = (v[k], v[(k + 1) % BINS]);
    let half = 0.5 * tektomancer_ids::pmath::atan2(a[1] + b[1], a[0] + b[0]);
    let f = [
        tektomancer_ids::pmath::cos(half),
        tektomancer_ids::pmath::sin(half),
    ];
    // Across the long axis is whichever of the side and its normal lies
    // nearer to the long axis's normal.
    let n1 = perp(e1);
    if dot(f, n1).abs() >= dot(perp(f), n1).abs() {
        (f, perp(f))
    } else {
        (perp(f), f)
    }
}

/// The point on the line through the centroid along `d` moved across to
/// share `t` of the region's extent along `d`'s normal.
fn at_share(region: &[Vec<P>], centroid: P, d: P, t: f64) -> P {
    let n = perp(d);
    let (lo, hi) = extent(region, n);
    let s = lo + t * (hi - lo) - dot(centroid, n);
    [centroid[0] + n[0] * s, centroid[1] + n[1] * s]
}
