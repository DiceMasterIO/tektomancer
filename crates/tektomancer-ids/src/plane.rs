//! Plane geometry on `[x, y]` points, over the portable [`pmath`] functions.
//!
//! The layers that lay lines on the ground (roads, lanes, fields, rivers)
//! measure them with these, so two layers that follow one line agree on it
//! to the bit.

use crate::pmath;

/// A point or a vector: x east, y south.
pub type P = [f64; 2];

/// The 16 compass directions × 1000, 22.5° apart, from east through south.
pub const COMPASS_16: [(i64, i64); 16] = [
    (1000, 0),
    (924, 383),
    (707, 707),
    (383, 924),
    (0, 1000),
    (-383, 924),
    (-707, 707),
    (-924, 383),
    (-1000, 0),
    (-924, -383),
    (-707, -707),
    (-383, -924),
    (0, -1000),
    (383, -924),
    (707, -707),
    (924, -383),
];

/// `a − b`.
#[must_use]
#[inline]
pub fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

/// `a · b`.
#[must_use]
#[inline]
pub fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// The z component of `a × b`.
#[must_use]
#[inline]
pub fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// The left normal of a direction (y south: a quarter turn).
#[must_use]
#[inline]
pub fn perp(d: P) -> P {
    [-d[1], d[0]]
}

/// `a + (b − a) t`.
#[must_use]
#[inline]
pub fn lerp(a: P, b: P, t: f64) -> P {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// Euclidean distance.
#[must_use]
#[inline]
pub fn dist(a: P, b: P) -> f64 {
    pmath::hypot(a[0] - b[0], a[1] - b[1])
}

/// The unit vector of `v`, or east for a null one.
#[must_use]
#[inline]
pub fn unit(v: P) -> P {
    let l = pmath::hypot(v[0], v[1]);
    if l > 1e-12 {
        [v[0] / l, v[1] / l]
    } else {
        [1.0, 0.0]
    }
}

/// How far along segment `a–b` its point closest to `p` lies, `0..=1`
/// (0 for a segment without length).
#[must_use]
#[inline]
pub fn foot(p: P, a: P, b: P) -> f64 {
    let ab = sub(b, a);
    let len2 = dot(ab, ab);
    if len2 > 0.0 {
        (dot(sub(p, a), ab) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The bounding box `[x0, y0, x1, y1]` of some points; inside out, from
/// `+∞` to `−∞`, for none.
#[must_use]
#[inline]
pub fn bounds<'a>(points: impl IntoIterator<Item = &'a P>) -> [f64; 4] {
    let empty = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    points.into_iter().fold(empty, |b, p| {
        [
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ]
    })
}
