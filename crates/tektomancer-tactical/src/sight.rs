//! Exact straight lines over the square grid, shared by the light pools of
//! the picture ([`crate::compose::light_los`]) and the line of sight of the
//! scene (`tektomancer-scene` `los.rs`), so both agree on what a wall hides.
//!
//! Coordinates are integers at `unit` steps per square and the ends of a
//! line never lie on a grid line, so nothing is rounded.

use crate::layout::EdgeAxis;

/// Where a line crosses one grid line across its first axis.
#[derive(Debug, Clone, Copy)]
pub struct Crossing {
    /// Its parameter along the line is `num / den`, `den > 0`.
    pub num: i64,
    /// See `num`.
    pub den: i64,
    /// The grid line.
    pub line: i64,
    /// The square it crosses the grid line in, along that line; for a
    /// vertex, the vertex's index.
    pub at: i64,
    /// Whether it passes exactly through a grid vertex.
    pub vertex: bool,
}

/// The crossings of the open line from `p` along `d` with the grid lines
/// across its first axis, by grid line. Swap the coordinates of both for
/// the other axis; the vertices are then found again.
#[inline]
pub fn crossings(p: (i64, i64), d: (i64, i64), unit: i64) -> impl Iterator<Item = Crossing> {
    let (lo, hi) = (p.0.min(p.0 + d.0), p.0.max(p.0 + d.0));
    (lo.div_euclid(unit) + 1..)
        .take_while(move |line| line * unit < hi)
        .map(move |line| {
            let step = line * unit - p.0;
            let den = d.0.abs();
            // The other coordinate there is p.1 + step d.1 / d.0 = n / den.
            let n = (p.1 * d.0 + step * d.1) * d.0.signum();
            Crossing {
                num: step * d.0.signum(),
                den,
                line,
                at: n.div_euclid(unit * den),
                vertex: n.rem_euclid(unit * den) == 0,
            }
        })
}

/// The corner rule: what stands at a vertex a line passes exactly through
/// blocks it only when it stands on both sides of the line. A line may
/// graze a wall end or the outside of a corner, but never slips through a
/// closed one.
#[derive(Debug, Clone, Copy, Default)]
pub struct Corner {
    sides: [bool; 2],
}

impl Corner {
    /// Marks a blocker on the side given by the sign of `side`; 0 lies on
    /// the line itself and marks neither.
    pub fn mark(&mut self, side: i64) {
        match side.signum() {
            1 => self.sides[0] = true,
            -1 => self.sides[1] = true,
            _ => {}
        }
    }

    /// Marks the arms `blocks` holds for, of the four edges meeting at
    /// vertex `(vx, vy)`, for a line of direction `(dx, dy)`.
    pub fn mark_arms(
        &mut self,
        (vx, vy): (i64, i64),
        (dx, dy): (i64, i64),
        blocks: impl Fn(EdgeAxis, i64, i64) -> bool,
    ) {
        // Arms N, S, E, W; the side is the sign of direction × arm.
        for (axis, x, y, side) in [
            (EdgeAxis::Vertical, vx, vy - 1, -dx),
            (EdgeAxis::Vertical, vx, vy, dx),
            (EdgeAxis::Horizontal, vx, vy, -dy),
            (EdgeAxis::Horizontal, vx - 1, vy, dy),
        ] {
            if blocks(axis, x, y) {
                self.mark(side);
            }
        }
    }

    /// Whether the corner blocks the line.
    #[must_use]
    pub fn blocks(self) -> bool {
        self.sides[0] && self.sides[1]
    }
}
