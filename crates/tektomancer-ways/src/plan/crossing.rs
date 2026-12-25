//! Crossing geometry: where a way meets its channel, the axis-aligned span
//! a bridge, ford or ferry occupies, and the straightened approach the way
//! takes onto it (`mockup-artifact.md` "Roads": bridges, fords and ferries
//! at real crossings; goal 37).
//!
//! Spans are axis-aligned so parapets fall on square edges and deck planks
//! run true. The axis is the one nearest the river's normal; the way is bent
//! onto it with Hermite blends that start and end on its own curve
//! (`approach`).

use super::approach::{finish, Lay};
use super::axis::{along, orient, Search};
use super::{square_centre, square_of, to_p, ChannelPlan, WayPlan, Window};
use crate::curve::{self, dist, Dense, Station, P};
use crate::input::{Crossing, CrossingKind, RiverChannel, RoadClass, Terrain, SQUARE_M};
use crate::standing::Standing;
use tektomancer_ids::plane::{cross, sub};

/// Straight run beyond each end of the span before the blend starts, metres.
pub const APPROACH_M: f64 = 4.0 * SQUARE_M;
/// Abutment length at each end of a bridge, in squares.
pub const ABUTMENT_SQ: i64 = 2;
/// Squares of landing stage a ferry pushes into the water on each bank.
pub const LANDING_SQ: i64 = 3;
/// Longest open water a roped ferry spans, squares (400 m). A longer
/// crossing is never cut to a pad: each of its shores gets a landing stage
/// of its own ([`super::shore`]; review 3.5-9).
pub const MAX_FERRY_SQ: i64 = 256;
/// A ferry's open water. Settle puts a record at a cell centre, often on the
/// shore, so the water may start a cell away along the axis; it may hold a
/// rock or a sand bar.
const FERRY_WATER: Search = Search {
    seed_sq: 64,
    gap_sq: 3,
    longest_sq: MAX_FERRY_SQ,
};

/// A resolved crossing on the global square lattice.
#[derive(Debug, Clone, PartialEq)]
pub struct CrossingPlan {
    /// Crossing id.
    pub id: u64,
    /// Bridge, ford or ferry.
    pub kind: CrossingKind,
    /// Index of the way.
    pub way: usize,
    /// Index of the channel.
    pub channel: usize,
    /// Whether the span runs east–west (else north–south).
    pub east_west: bool,
    /// Across-axis square range (rows for east–west spans), inclusive.
    pub rows: (i64, i64),
    /// Along-axis squares holding water in any row, inclusive.
    pub water: (i64, i64),
    /// Along-axis squares of the whole structure, inclusive.
    pub span: (i64, i64),
    /// Deck level (bridges) in feet.
    pub deck_ft: i16,
    /// Stone arch (else timber) for bridges.
    pub stone: bool,
    /// Road class.
    pub class: RoadClass,
    /// Channel width, metres.
    pub width_m: f64,
}

impl CrossingPlan {
    /// Global `(gx, gy)` of along index `a` and across index `r`.
    #[must_use]
    pub fn square(&self, a: i64, r: i64) -> (i64, i64) {
        orient(self.east_west, a, r)
    }
}

/// Where a crossing record stands, world metres.
pub(super) fn position(c: &Crossing) -> P {
    to_p([c.x_m, c.y_m])
}

/// Whether a crossing record's work can reach `win`.
pub(super) fn reaches(c: &Crossing, win: Window) -> bool {
    win.dist_m(position(c)) <= reach_m(c)
}

/// Resolves every crossing of `records` that can reach `win`, in their
/// order, straightening its way. Also returns the ids of those that met no
/// way or no water.
pub fn plan_all<'a>(
    win: Window,
    records: impl IntoIterator<Item = &'a Crossing>,
    ways: &mut [WayPlan],
    channels: &mut Vec<ChannelPlan>,
    terrain: &dyn Terrain,
    standing: &Standing,
) -> (Vec<CrossingPlan>, Vec<u64>) {
    let (mut out, mut orphans) = (Vec::new(), Vec::new());
    for c in records.into_iter().filter(|c| reaches(c, win)) {
        match plan_one(c, position(c), ways, channels, terrain, standing) {
            Some(p) => out.push(p),
            None => orphans.push(c.id),
        }
    }
    (out, orphans)
}

fn pick_way(c: &Crossing, pos: P, ways: &[WayPlan]) -> Option<(usize, curve::Hit)> {
    let mut best: Option<(f64, usize, curve::Hit)> = None;
    for (i, w) in ways.iter().enumerate() {
        if let Some(h) = w.dense.nearest(pos, 150.0) {
            let score = h.d + if w.class == c.road_class { 0.0 } else { 60.0 };
            if best.is_none_or(|b| score < b.0) {
                best = Some((score, i, h));
            }
        }
    }
    best.map(|(_, i, h)| (i, h))
}

/// Half-length of a synthetic channel of width `w` metres.
fn synthetic_half(w: f64) -> f64 {
    (3.0 * w).max(60.0)
}

/// How far from a crossing record its work can reach, metres: the foot on
/// its way lies within 150 m of it, and a synthetic channel runs its
/// half-length plus half its width (and a bank square) from the foot.
/// A window this far away must plan it, or a neighbour that does paints
/// water this one lacks (review round 2 #34: `1.5 w + 150` fell short for
/// crossings wider than 75 m).
#[must_use]
pub fn reach_m(c: &Crossing) -> f64 {
    let w = f64::from(c.width_m).max(3.0);
    let structure = f64::from(c.width_m) * 1.5 + 150.0;
    let reach = structure.max(150.0 + synthetic_half(w) + w / 2.0 + SQUARE_M);
    // An open-water ferry may reach a far shore up to its longest span
    // away, and every window it reaches must plan it (review 3.5-9).
    #[allow(clippy::cast_precision_loss)] // a small constant
    let ferry = 150.0 + (MAX_FERRY_SQ + 2 * LANDING_SQ) as f64 * SQUARE_M;
    if c.water == "river" {
        reach
    } else {
        reach.max(ferry)
    }
}

fn synthetic_channel(c: &Crossing, foot: P, dir: P) -> ChannelPlan {
    let w = f64::from(c.width_m).max(3.0);
    let half = synthetic_half(w);
    let n = [-dir[1], dir[0]];
    let depth = match c.kind {
        CrossingKind::Ford => 0.5,
        _ => 0.8 + 0.4 * f64::from(c.order),
    };
    ChannelPlan::new(&RiverChannel {
        id: c.id,
        centreline: vec![
            [foot[0] - n[0] * half, foot[1] - n[1] * half],
            [foot[0] + n[0] * half, foot[1] + n[1] * half],
        ],
        width_m: w,
        depth_m: depth,
    })
}

/// The intersection of two dense curves nearest `pos`, if any.
fn intersect(a: &Dense, b: &Dense, pos: P, reach: f64) -> Option<P> {
    let near = |s: &Station| dist(s.p, pos) <= reach;
    let mut best: Option<(f64, P)> = None;
    for ra in &a.runs {
        for wa in ra.windows(2).filter(|w| near(&w[0])) {
            for rb in &b.runs {
                for wb in rb.windows(2).filter(|w| near(&w[0])) {
                    if let Some(x) = seg_x(wa[0].p, wa[1].p, wb[0].p, wb[1].p) {
                        let d = dist(x, pos);
                        if best.is_none_or(|bb| d < bb.0) {
                            best = Some((d, x));
                        }
                    }
                }
            }
        }
    }
    best.map(|b| b.1)
}

/// Where segment `p–p2` meets segment `q–q2`, if it does.
fn seg_x(p: P, p2: P, q: P, q2: P) -> Option<P> {
    let r = sub(p2, p);
    let s = sub(q2, q);
    let den = cross(r, s);
    if den.abs() < 1e-12 {
        return None;
    }
    let qp = sub(q, p);
    let t = cross(qp, s) / den;
    let u = cross(qp, r) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then(|| curve::lerp(p, p2, t))
}

/// The channel nearest `hit` on the way, or a synthetic one laid square to
/// the way there.
fn channel_at(
    c: &Crossing,
    hit: &curve::Hit,
    channels: &mut Vec<ChannelPlan>,
    standing: &Standing,
) -> usize {
    let nearest = channels
        .iter()
        .enumerate()
        .filter(|(_, ch)| !ch.guide)
        .filter_map(|(i, ch)| ch.dense.nearest(hit.foot, 150.0).map(|h| (h.d, i)))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, i)) = nearest {
        return i;
    }
    let mut ch = synthetic_channel(c, hit.foot, hit.dir);
    // A crossing over a lake or the sea already has its water: the
    // synthetic channel only orients it and paints nothing.
    ch.guide = standing.at(square_of(hit.foot[0]), square_of(hit.foot[1]));
    channels.push(ch);
    channels.len() - 1
}

/// The along-axis squares of `ch`'s water under `rows` around `mid`.
#[allow(clippy::cast_possible_truncation)] // small indices
fn channel_water(
    ch: &ChannelPlan,
    east_west: bool,
    rows: (i64, i64),
    mid: i64,
) -> Option<(i64, i64)> {
    let reach = ((ch.width_m * 2.0 + 60.0) / SQUARE_M).ceil() as i64;
    let mut water: Option<(i64, i64)> = None;
    for r in rows.0..=rows.1 {
        for a in mid - reach..=mid + reach {
            let (gx, gy) = orient(east_west, a, r);
            if ch.is_water(square_centre(gx, gy)) {
                water = Some(water.map_or((a, a), |(lo, hi)| (lo.min(a), hi.max(a))));
            }
        }
    }
    water
}

/// Lays one crossing record on the way nearest it; `None` when no way
/// passes or the way meets no water there.
pub(super) fn plan_one(
    c: &Crossing,
    pos: P,
    ways: &mut [WayPlan],
    channels: &mut Vec<ChannelPlan>,
    terrain: &dyn Terrain,
    standing: &Standing,
) -> Option<CrossingPlan> {
    let (way, hit) = pick_way(c, pos, ways)?;
    let channel = channel_at(c, &hit, channels, standing);
    let ch = &channels[channel];
    let centre = intersect(&ways[way].dense, &ch.dense, pos, 200.0).unwrap_or(hit.foot);
    let flow = ch.dense.nearest(centre, 1e9)?.dir;
    let east_west = flow[1].abs() >= flow[0].abs();
    let rows = rows_for(c.kind, &ways[way], east_west, centre);
    let mid = square_of(along(east_west, centre));
    let open = |a: i64, r: i64| {
        let (gx, gy) = orient(east_west, a, r);
        terrain.open_water(gx, gy)
    };
    let water = if c.water != "river" && open(mid, rows.0).is_some() {
        // Open water the terrain knows: the whole of it, shore to shore.
        FERRY_WATER.stretch(mid, |a| (rows.0..=rows.1).any(|r| open(a, r) == Some(true)))?
    } else {
        channel_water(ch, east_west, rows, mid)?
    };
    let lay = Lay {
        id: c.id,
        kind: c.kind,
        way,
        channel,
        centre,
        east_west,
        rows,
        water,
        width_m: ch.width_m,
    };
    finish(&lay, ways, terrain).map(|(plan, _)| plan)
}

/// The across-axis rows a crossing of `kind` on `way` occupies around
/// `centre`.
#[allow(clippy::cast_possible_truncation)] // world squares are far below 2^63
pub(super) fn rows_for(
    kind: CrossingKind,
    way: &WayPlan,
    east_west: bool,
    centre: P,
) -> (i64, i64) {
    let spec = way.spec;
    let width = match kind {
        CrossingKind::Bridge => spec.deck_sq.min(spec.width_sq).max(2),
        CrossingKind::Ferry => spec.width_sq.min(3),
        CrossingKind::Ford => spec.width_sq,
    };
    let across_m = along(!east_west, centre);
    let h = i64::from(width / 2);
    if width % 2 == 1 {
        let r = square_of(across_m);
        (r - h, r + h)
    } else {
        let b = (across_m / SQUARE_M).round() as i64;
        (b - h, b + h - 1)
    }
}

#[cfg(test)]
#[path = "crossing_tests.rs"]
mod tests;
