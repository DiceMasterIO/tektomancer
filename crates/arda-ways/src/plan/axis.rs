//! The axis a crossing or a landing runs along. Its squares are counted
//! along it (`a`, over the water) and across it (`r`, the rows of the road).

use crate::curve::P;

/// `(x, y)` of along value `a` and across value `r`. Its own inverse: given
/// `(x, y)` it returns `(a, r)`.
#[must_use]
pub const fn orient<T: Copy>(east_west: bool, a: T, r: T) -> (T, T) {
    if east_west {
        (a, r)
    } else {
        (r, a)
    }
}

/// The along coordinate of `p`.
pub(super) const fn along(east_west: bool, p: P) -> f64 {
    orient(east_west, p[0], p[1]).0
}

/// The point at along coordinate `a` and across coordinate `r`.
pub(super) const fn point(east_west: bool, a: f64, r: f64) -> P {
    let (x, y) = orient(east_west, a, r);
    [x, y]
}

/// How the water under a crossing is searched, in squares.
pub(super) struct Search {
    /// How far from the way the water may start.
    pub seed_sq: i64,
    /// Dry squares the water may be broken by and still be one stretch.
    pub gap_sq: i64,
    /// The longest stretch one crossing spans.
    pub longest_sq: i64,
}

impl Search {
    /// The inclusive along-axis stretch of squares `wet` holds for: from the
    /// one nearest `mid`, grown both ways across the gaps allowed. `None`
    /// when there is no water within reach or its stretch is too long.
    pub fn stretch(&self, mid: i64, wet: impl Fn(i64) -> bool) -> Option<(i64, i64)> {
        let seed = (0..=self.seed_sq)
            .flat_map(|d| [mid - d, mid + d])
            .find(|&a| wet(a))?;
        let (mut lo, mut hi) = (seed, seed);
        while let Some(a) = (hi + 1..=hi + 1 + self.gap_sq).find(|&a| wet(a)) {
            hi = a;
            if hi - lo > self.longest_sq {
                return None;
            }
        }
        while let Some(a) = (lo - 1 - self.gap_sq..lo).rev().find(|&a| wet(a)) {
            lo = a;
            if hi - lo > self.longest_sq {
                return None;
            }
        }
        Some((lo, hi))
    }
}
