//! Ferry landings where a way meets open water too wide to rope across
//! (review 3.5-9).
//!
//! A ferry whose open water the terrain shows within
//! [`super::crossing::MAX_FERRY_SQ`] squares is laid whole, rope and both
//! landings ([`super::crossing`]). Longer crossings (a sea route to an
//! island) are never cut to a pad and never dropped: wherever a way's
//! centreline runs from land into open water ([`Terrain::open_water`]), a
//! landing stage is laid from that shore into the water, with a boat at
//! its end. Each shore is found from the way's own geometry and the
//! terrain, both pure functions of position, so every window that sees a
//! shore lays the same landing (goal 46), however far the other shore is.

use super::axis::{along, orient, point};
use super::crossing::{position, rows_for, CrossingPlan, LANDING_SQ};
use super::{square_of, WayPlan, Window};
use crate::curve::P;
use crate::input::{Crossing, CrossingKind, Terrain, SQUARE_M};
use tektomancer_ids::plane::sub;

/// How far from the window a shore is looked for, metres: past the
/// landing's own reach.
const SEARCH_M: f64 = 60.0;
/// How far past a way's end its landing may lie, metres.
const END_REACH_M: f64 = 420.0;
/// How far from an open-water record its way may pass, metres (the ways'
/// own rule for a record's way).
const RECORD_REACH_M: f64 = 150.0;

/// A landing stage from a shore square into open water.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Landing {
    /// Index of the way.
    pub way: usize,
    /// Whether the stage runs east–west (else north–south).
    pub east_west: bool,
    /// Along-axis index of the last land square.
    pub shore: i64,
    /// `+1` when the water lies at higher along-axis indices, else `-1`.
    pub towards: i64,
    /// Across-axis rows, inclusive.
    pub rows: (i64, i64),
}

impl Landing {
    /// Global `(gx, gy)` of along index `a` and across index `r`.
    #[must_use]
    pub fn square(&self, a: i64, r: i64) -> (i64, i64) {
        orient(self.east_west, a, r)
    }

    /// The stage from land point `land` of way `way` along the axis nearest
    /// `heading`.
    fn leaving(ways: &[WayPlan], way: usize, land: P, heading: P) -> Self {
        let east_west = runs_east_west(heading);
        Self {
            way,
            east_west,
            shore: square_of(along(east_west, land)),
            towards: if along(east_west, heading) >= 0.0 {
                1
            } else {
                -1
            },
            rows: rows_for(CrossingKind::Ferry, &ways[way], east_west, land),
        }
    }
}

/// Whether the axis nearest `heading` is the east–west one.
fn runs_east_west(heading: P) -> bool {
    heading[0].abs() >= heading[1].abs()
}

/// The landings found so far, and what they are looked for against.
struct Shores<'a> {
    ways: &'a [WayPlan],
    crossings: &'a [CrossingPlan],
    terrain: &'a dyn Terrain,
    found: Vec<Landing>,
}

impl Shores<'_> {
    /// Whether open water lies at `p`, when the terrain knows.
    fn wet(&self, p: P) -> Option<bool> {
        self.terrain.open_water(square_of(p[0]), square_of(p[1]))
    }

    /// Keeps `landing` unless it is known or global square `(gx, gy)` on its
    /// shore lies in a laid crossing's structure.
    fn add(&mut self, landing: Landing, (gx, gy): (i64, i64)) {
        let margin = LANDING_SQ + 1;
        let laid = self.crossings.iter().any(|c| {
            let (a, r) = orient(c.east_west, gx, gy);
            (c.span.0 - margin..=c.span.1 + margin).contains(&a)
                && (c.rows.0 - 1..=c.rows.1 + 1).contains(&r)
        });
        if !laid && !self.found.contains(&landing) {
            self.found.push(landing);
        }
    }

    /// Adds the landing from land point `from` of way `way` straight ahead
    /// along the axis nearest `heading`, at the first open water within
    /// [`END_REACH_M`].
    fn ahead(&mut self, way: usize, from: P, heading: P) {
        if self.wet(from) != Some(false) {
            return;
        }
        let east_west = runs_east_west(heading);
        let axis = point(east_west, along(east_west, heading).signum(), 0.0);
        #[allow(clippy::cast_possible_truncation)] // a small count
        let steps = (END_REACH_M / SQUARE_M) as i32;
        let at = |k: i32| {
            let m = f64::from(k) * SQUARE_M;
            [from[0] + axis[0] * m, from[1] + axis[1] * m]
        };
        let Some(k) = (1..=steps).find(|&k| self.wet(at(k)) == Some(true)) else {
            return;
        };
        // The last land before the water; at the first step the point itself.
        let land = if k == 1 { from } else { at(k - 1) };
        let l = Landing::leaving(self.ways, way, land, heading);
        let shore = l.square(l.shore, l.rows.0);
        self.add(l, shore);
    }
}

/// Every landing at a shore of open water within `SEARCH_M` of the
/// window, by way and arc length; `unlaid` are the crossing records no
/// crossing was laid for. None when the terrain cannot say where open water
/// is.
#[must_use]
pub fn plan_all<'a>(
    win: Window,
    ways: &[WayPlan],
    crossings: &[CrossingPlan],
    unlaid: impl IntoIterator<Item = &'a Crossing>,
    terrain: &dyn Terrain,
) -> Vec<Landing> {
    let mut shores = Shores {
        ways,
        crossings,
        terrain,
        found: Vec::new(),
    };
    // An open-water record too wide to rope, whose way passes the shore
    // without entering the water: the landing runs from the way's nearest
    // point towards the record.
    for c in unlaid.into_iter().filter(|c| c.water != "river") {
        let at = position(c);
        if win.dist_m(at) > SEARCH_M + END_REACH_M + RECORD_REACH_M {
            continue;
        }
        let best = ways
            .iter()
            .enumerate()
            .filter_map(|(i, w)| {
                w.dense
                    .nearest(at, RECORD_REACH_M)
                    .map(|h| (h.d, i, h.foot))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        if let Some((_, way, foot)) = best {
            shores.ahead(way, foot, sub(at, foot));
        }
    }
    // A way that ends at the shore (settle stops a ferry's road at the
    // water's edge): the landing runs on from its end, straight ahead.
    for (way, w) in ways.iter().enumerate() {
        let v = &w.vertices[..];
        let (&[first, second, ..], &[.., before, last]) = (v, v) else {
            continue;
        };
        for (end, prev) in [(first, second), (last, before)] {
            if win.dist_m(end) <= SEARCH_M + END_REACH_M {
                shores.ahead(way, end, sub(end, prev));
            }
        }
    }
    // A way that runs from land into the water, or out of it.
    for (way, w) in ways.iter().enumerate() {
        for pair in w.dense.runs.iter().flat_map(|run| run.windows(2)) {
            let (a, b) = (pair[0].p, pair[1].p);
            if win.dist_m(a) > SEARCH_M && win.dist_m(b) > SEARCH_M {
                continue;
            }
            let (Some(wet_a), Some(wet_b)) = (shores.wet(a), shores.wet(b)) else {
                return Vec::new();
            };
            if wet_a == wet_b {
                continue;
            }
            let (land, water) = if wet_a { (b, a) } else { (a, b) };
            let l = Landing::leaving(ways, way, land, sub(water, land));
            shores.add(l, (square_of(land[0]), square_of(land[1])));
        }
    }
    shores.found
}
