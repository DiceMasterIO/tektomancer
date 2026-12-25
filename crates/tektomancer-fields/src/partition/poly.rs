//! Plane geometry of the field partition: polygons clipped by half-planes,
//! their area moments and principal axes, and distances to segments.
//!
//! A region is a list of polygon pieces (a kinked cut leaves one side as
//! two pieces meeting along a line); its moments are the pieces' sums.
//! Moments are taken about a local origin, since world squares reach 10^5
//! and their cubes would lose precision.

pub use tektomancer_ids::plane::{cross, dist, dot, foot, lerp, perp, sub, unit, P};

/// `d` turned by `a` radians.
#[must_use]
pub fn rotate(d: P, a: f64) -> P {
    let (s, c) = tektomancer_ids::pmath::sin_cos(a);
    [d[0] * c - d[1] * s, d[0] * s + d[1] * c]
}

/// The part of `poly` where `dot(n, p − c) ≥ 0` (Sutherland–Hodgman).
#[must_use]
pub fn clip(poly: &[P], n: P, c: P) -> Vec<P> {
    let f = |p: P| dot(n, sub(p, c));
    let mut out = Vec::with_capacity(poly.len() + 2);
    for (i, &a) in poly.iter().enumerate() {
        let b = poly[(i + 1) % poly.len()];
        let (fa, fb) = (f(a), f(b));
        if fa >= 0.0 {
            out.push(a);
        }
        if (fa >= 0.0) != (fb >= 0.0) {
            out.push(lerp(a, b, fa / (fa - fb)));
        }
    }
    if out.len() < 3 {
        out.clear();
    }
    out
}

/// Clips every piece of a region, dropping the empty ones.
#[must_use]
pub fn clip_region(region: &[Vec<P>], n: P, c: P) -> Vec<Vec<P>> {
    region
        .iter()
        .map(|p| clip(p, n, c))
        .filter(|p| p.len() >= 3)
        .collect()
}

/// Area moments of a region.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moments {
    /// Area, squares².
    pub area: f64,
    /// Centroid.
    pub centroid: P,
    /// Central second moments per unit area: `[xx, xy, yy]`.
    pub cov: [f64; 3],
}

/// The moments of a region about local origin `o`.
#[must_use]
pub fn moments(region: &[Vec<P>], o: P) -> Moments {
    let (mut a, mut sx, mut sy, mut ixx, mut ixy, mut iyy) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for piece in region {
        let (mut pa, mut px, mut py, mut pxx, mut pxy, mut pyy) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for (i, &p) in piece.iter().enumerate() {
            let q = piece[(i + 1) % piece.len()];
            let (x0, y0, x1, y1) = (p[0] - o[0], p[1] - o[1], q[0] - o[0], q[1] - o[1]);
            let cr = x0 * y1 - x1 * y0;
            pa += cr;
            px += (x0 + x1) * cr;
            py += (y0 + y1) * cr;
            pxx += (x0 * x0 + x0 * x1 + x1 * x1) * cr;
            pyy += (y0 * y0 + y0 * y1 + y1 * y1) * cr;
            pxy += (x0 * y1 + 2.0 * x0 * y0 + 2.0 * x1 * y1 + x1 * y0) * cr;
        }
        // Pieces keep their parent's winding; normalise each anyway.
        let s = if pa < 0.0 { -1.0 } else { 1.0 };
        a += s * pa / 2.0;
        sx += s * px / 6.0;
        sy += s * py / 6.0;
        ixx += s * pxx / 12.0;
        iyy += s * pyy / 12.0;
        ixy += s * pxy / 24.0;
    }
    if a <= 1e-9 {
        return Moments {
            area: 0.0,
            centroid: o,
            cov: [0.0; 3],
        };
    }
    let (cx, cy) = (sx / a, sy / a);
    Moments {
        area: a,
        centroid: [cx + o[0], cy + o[1]],
        cov: [ixx / a - cx * cx, ixy / a - cx * cy, iyy / a - cy * cy],
    }
}

/// The long (major) axis of a covariance.
#[must_use]
pub fn major_axis(cov: [f64; 3]) -> P {
    let th = 0.5 * tektomancer_ids::pmath::atan2(2.0 * cov[1], cov[0] - cov[2]);
    let (s, c) = tektomancer_ids::pmath::sin_cos(th);
    [c, s]
}

/// The extent `[min, max]` of a region projected onto `d`.
#[must_use]
pub fn extent(region: &[Vec<P>], d: P) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for p in region.iter().flatten() {
        let v = dot(*p, d);
        lo = lo.min(v);
        hi = hi.max(v);
    }
    (lo, hi)
}

/// Whether a polygon holds a point (even–odd rule; points on an edge
/// shared by two polygons go to exactly one of them).
#[must_use]
pub fn contains(poly: &[P], p: P) -> bool {
    let mut inside = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + n - 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
    }
    inside
}

/// Whether any piece of a region holds a point.
#[must_use]
pub fn region_contains(region: &[Vec<P>], p: P) -> bool {
    region.iter().any(|piece| contains(piece, p))
}

/// The bounding box `[x0, y0, x1, y1]` of a region.
#[must_use]
pub fn bbox(region: &[Vec<P>]) -> [f64; 4] {
    tektomancer_ids::plane::bounds(region.iter().flatten())
}

/// The closest point to `p` on segment `a–b`.
#[must_use]
pub fn closest_on_segment(p: P, a: P, b: P) -> P {
    lerp(a, b, foot(p, a, b))
}

/// The closest point to `p` on a closed polygon's outline.
#[must_use]
pub fn closest_on_outline(poly: &[P], p: P) -> (f64, P) {
    let mut best = (f64::INFINITY, p);
    for i in 0..poly.len() {
        let q = closest_on_segment(p, poly[i], poly[(i + 1) % poly.len()]);
        let d = dist(q, p);
        if d < best.0 {
            best = (d, q);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rectangle_has_its_moments_and_halves() {
        let r = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 4.0], [0.0, 4.0]];
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} {b}");
        let m = moments(std::slice::from_ref(&r), [3.0, 1.0]);
        near(m.area, 40.0);
        near(m.centroid[0], 5.0);
        near(m.cov[0], 100.0 / 12.0);
        near(m.cov[1], 0.0);
        near(m.cov[2], 16.0 / 12.0);
        near(major_axis(m.cov)[0].abs(), 1.0);
        let left = moments(&[clip(&r, [-1.0, 0.0], [5.0, 0.0])], [0.0; 2]);
        near(left.area, 20.0);
        near(left.centroid[0], 2.5);
        assert!(contains(&r, [1.0, 1.0]) && !contains(&r, [11.0, 1.0]));
        let (d, q) = closest_on_outline(&r, [5.0, 1.0]);
        near(d, 1.0);
        near(q[1], 0.0);
    }
}
