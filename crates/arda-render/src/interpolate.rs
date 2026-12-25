//! Fixed-point curves the renderer shares: the Q12 smoothstep and the uniform
//! cubic B-spline.

/// Q12 one.
pub(crate) const ONE: i64 = 4_096;

/// Smoothstep from `e0` to `e1` (either order), Q12.
pub(crate) fn smooth(e0: i64, e1: i64, x: i64) -> i64 {
    let t = ((x - e0) * ONE / (e1 - e0)).clamp(0, ONE);
    t * t / ONE * (3 * ONE - 2 * t) / ONE
}

/// Uniform cubic B-spline weights and their derivatives for `t` in Q16.
pub(crate) fn bspline(t: i64) -> ([i64; 4], [i64; 4]) {
    let one = 1_i64 << 16;
    let t2 = (t * t) >> 16;
    let t3 = (t2 * t) >> 16;
    let u = one - t;
    let u2 = (u * u) >> 16;
    let u3 = (u2 * u) >> 16;
    (
        [
            u3 / 6,
            (3 * t3 - 6 * t2 + 4 * one) / 6,
            (-3 * t3 + 3 * t2 + 3 * t + one) / 6,
            t3 / 6,
        ],
        [
            -u2 / 2,
            (3 * t2 - 4 * t) / 2,
            (-3 * t2 + 2 * t + one) / 2,
            t2 / 2,
        ],
    )
}
