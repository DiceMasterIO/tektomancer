//! The corners a cut makes where it meets the boundary of its region.

use super::cut::Cut;
use super::poly::{
    closest_on_outline, closest_on_segment, cross, dist, dot, lerp, perp, region_contains, sub,
    unit, P,
};
use super::split::{Builder, MIN_CORNER_DEG, MIN_WIDTH};

/// How far outside a region's clipped outline a meeting with a cut above
/// it still counts as on its boundary, squares (a road's stand-in line
/// strays from the road by a few squares).
const NEAR_OUTLINE: f64 = 6.0;

impl Builder<'_, '_> {
    /// The sharpest corner, degrees (0°–90°), that the polyline `cut`
    /// makes where it meets the boundary of `region`: its outline, and
    /// the block outline and cuts above it as they really run (a road's
    /// region is clipped along a straight stand-in, so the outline alone
    /// can miss where a cut meets the road, its end rays or the block
    /// edge beyond the stand-in). With `slivers`, a boundary
    /// edge that runs within [`MIN_WIDTH`] of the cut at a shallow angle
    /// without crossing it counts too: the cut would cut off a sliver
    /// whose sharp tip another edge blunts. 90° when it meets none.
    pub(super) fn corner_deg(&self, region: &[Vec<P>], cut: &[P], slivers: bool) -> f64 {
        let mut least = 90.0_f64;
        let inside = |x: P| region_contains(region, x);
        for piece in region {
            let n = piece.len();
            for i in 0..n {
                let (a, b) = (piece[i], piece[(i + 1) % n]);
                let nrm = perp(unit(sub(b, a)));
                // Inside on both sides: an edge between two pieces.
                let inner = |x: P| {
                    let probe = |k: f64| [x[0] + nrm[0] * k, x[1] + nrm[1] * k];
                    inside(probe(0.05)) && inside(probe(-0.05))
                };
                for s in cut.windows(2) {
                    let Some((x, deg)) = crossing(s[0], s[1], a, b) else {
                        continue;
                    };
                    if !inner(x) {
                        least = least.min(deg);
                    }
                }
                let e = sub(b, a);
                let mid = lerp(a, b, 0.5);
                if slivers && dot(e, e) >= 4.0 && !inner(mid) {
                    let (gap, dir) = nearest_on(cut, mid);
                    let deg =
                        tektomancer_ids::pmath::acos(dot(unit(e), dir).abs().min(1.0)).to_degrees();
                    let close = nearest_on(cut, a).0.min(nearest_on(cut, b).0);
                    if deg < MIN_CORNER_DEG && close.min(gap) < MIN_WIDTH {
                        least = least.min(deg);
                    }
                }
            }
        }
        let near = |x: P| {
            inside(x)
                || region
                    .iter()
                    .any(|piece| closest_on_outline(piece, x).0 <= NEAR_OUTLINE)
        };
        let rim = std::iter::once(self.rim.as_slice());
        for up in rim.chain(self.above.iter().map(Cut::points)) {
            for e in up.windows(2) {
                for s in cut.windows(2) {
                    if let Some((x, deg)) = crossing(s[0], s[1], e[0], e[1]) {
                        if deg < least && near(x) {
                            least = deg;
                        }
                    }
                }
            }
        }
        least
    }
}

/// The distance from `p` to the polyline `cut` and the unit direction of
/// its nearest segment.
fn nearest_on(cut: &[P], p: P) -> (f64, P) {
    let mut best = (f64::INFINITY, [1.0, 0.0]);
    for s in cut.windows(2) {
        let d = dist(closest_on_segment(p, s[0], s[1]), p);
        if d < best.0 {
            best = (d, unit(sub(s[1], s[0])));
        }
    }
    best
}

/// Where segment `p`–`q` crosses segment `a`–`b`, and the acute angle
/// between them, degrees; `None` if they do not cross (or run parallel).
fn crossing(p: P, q: P, a: P, b: P) -> Option<(P, f64)> {
    let (r, e) = (sub(q, p), sub(b, a));
    let (lr, le) = (dist(q, p), dist(b, a));
    let den = cross(r, e);
    if lr < 1e-9 || le < 1e-9 || den.abs() < 1e-12 * lr * le {
        return None;
    }
    let ap = sub(a, p);
    let (t, u) = (cross(ap, e) / den, cross(ap, r) / den);
    if !(0.0..=1.0).contains(&t) || !(0.0..=1.0).contains(&u) {
        return None;
    }
    let c = (dot(r, e) / (lr * le)).abs().min(1.0);
    Some((lerp(p, q, t), tektomancer_ids::pmath::acos(c).to_degrees()))
}
