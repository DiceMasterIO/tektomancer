// Arithmetic bounds: samples are i32, secants are at most 2^32-1,
// harmonic-tangent products fit i128, Hermite basis <=1000 and sums fit i64.
// Bounded interpolation returns the original four-corner i32 range.
#![allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
// Bounded affine-preserving candidate, with no domain warp or noise changes.
// Symmetric average of x-then-y and y-then-x monotone Hermite interpolation.

use tektomancer_core::fixed::round_ratio;

fn tangent(a: i64, b: i64) -> i64 {
    if a == 0 || b == 0 || a.signum() != b.signum() {
        0
    } else {
        round_ratio(2 * i128::from(a) * i128::from(b), i128::from(a + b)) as i64
    }
}

pub(crate) fn cubic(p: [i64; 4], r: i32) -> i64 {
    let r = i64::from(r);
    let r2 = r * r;
    let r3 = r2 * r;
    let m1 = tangent(p[1] - p[0], p[2] - p[1]);
    let m2 = tangent(p[2] - p[1], p[3] - p[2]);
    let n = (2 * r3 - 30 * r2 + 1000) * p[1]
        + (r3 - 20 * r2 + 100 * r) * m1
        + (-2 * r3 + 30 * r2) * p[2]
        + (r3 - 10 * r2) * m2;
    (round_ratio(i128::from(n), 1000) as i64).clamp(p[1].min(p[2]), p[1].max(p[2]))
}

pub(crate) fn sample(x: i32, y: i32, at: impl Fn(i32, i32) -> i32) -> i32 {
    let (kx, ky, rx, ry) = (
        x.div_euclid(10),
        y.div_euclid(10),
        x.rem_euclid(10),
        y.rem_euclid(10),
    );
    let mut rows = [0; 4];
    let mut cols = [0; 4];
    for j in 0..4 {
        let mut row = [0; 4];
        let mut col = [0; 4];
        for i in 0..4 {
            row[i] = i64::from(at(kx + i as i32 - 1, ky + j as i32 - 1));
            col[i] = i64::from(at(kx + j as i32 - 1, ky + i as i32 - 1));
        }
        rows[j] = cubic(row, rx);
        cols[j] = cubic(col, ry);
    }
    round_ratio(i128::from(cubic(rows, ry) + cubic(cols, rx)), 2) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn affine_planes_are_exact_at_every_phase() {
        for (a, b) in [
            (1000, 0),
            (0, 1000),
            (3000, 1000),
            (-3000, 1000),
            (1000, -3000),
        ] {
            for (tx, ty) in [(0, 0), (13, -27), (-19, 31)] {
                let plane = |kx, ky| 300_000 + a * (kx * 10 + tx) + b * (ky * 10 + ty);
                for (x, y) in (-20..31).flat_map(|x| (-20..31).map(move |y| (x, y))) {
                    let want = 300_000 + a * (x + tx) + b * (y + ty);
                    assert_eq!(sample(x, y, plane), want);
                }
            }
        }
    }

    #[test]
    fn samples_stay_between_corners_and_transpose() {
        let fields: [fn(i32, i32) -> i32; 4] = [
            |x, y| x * x + y * y,
            |x, y| x * x - y * y,
            |x, _| if x < 0 { 0 } else { 100_000 },
            |x, y| if (x + y) % 2 == 0 { i32::MIN } else { i32::MAX },
        ];
        for at in fields {
            for (x, y) in (-20..31).flat_map(|x: i32| (-20..31).map(move |y: i32| (x, y))) {
                let (kx, ky) = (x.div_euclid(10), y.div_euclid(10));
                let corners = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| at(kx + i, ky + j));
                let h = sample(x, y, at);
                assert!(corners.iter().min().unwrap() <= &h && &h <= corners.iter().max().unwrap());
                assert_eq!(h, sample(y, x, |a, b| at(b, a)));
                if x % 10 == 0 && y % 10 == 0 {
                    assert_eq!(h, at(kx, ky));
                }
            }
        }
    }
}
