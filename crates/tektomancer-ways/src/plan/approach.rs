//! Completing a laid crossing: its abutments and deck level, and the
//! straightened approach its way takes onto the span.

use super::axis::{along, point};
use super::crossing::{CrossingPlan, ABUTMENT_SQ, APPROACH_M};
use super::WayPlan;
use crate::curve::{self, dist, hermite, unit, Dense, Station, P};
use crate::input::{m_to_ft, CrossingKind, RoadClass, Terrain, SQUARE_M};
use tektomancer_ids::plane::sub;

/// A crossing placed on the lattice, before its structure and approach.
pub(super) struct Lay {
    /// Crossing id.
    pub id: u64,
    /// Bridge, ford or ferry.
    pub kind: CrossingKind,
    /// Index of the way.
    pub way: usize,
    /// Index of the channel.
    pub channel: usize,
    /// Where the way meets the water.
    pub centre: P,
    /// Span axis.
    pub east_west: bool,
    /// Across-axis rows.
    pub rows: (i64, i64),
    /// Along-axis squares holding water.
    pub water: (i64, i64),
    /// Channel width, metres.
    pub width_m: f64,
}

/// Completes a laid crossing: abutments, deck level, the plan, and the
/// way straightened onto the span. Also returns the arc range of the way
/// the approach replaced, if any.
#[allow(clippy::cast_precision_loss)] // widths and indices are small
pub(super) fn finish(
    l: &Lay,
    ways: &mut [WayPlan],
    terrain: &dyn Terrain,
) -> Option<(CrossingPlan, Option<(f64, f64)>)> {
    let Lay {
        way: wi,
        east_west,
        rows,
        water,
        ..
    } = *l;
    let way = &mut ways[wi];
    let road = way.dense.nearest(l.centre, 1e9)?;
    let sign = if along(east_west, road.dir) >= 0.0 {
        1.0
    } else {
        -1.0
    };
    let bridge = l.kind == CrossingKind::Bridge;
    let abut = if bridge { ABUTMENT_SQ } else { 0 };
    let span = (water.0 - abut, water.1 + abut);
    let stone = bridge
        && (way.class == RoadClass::Highway || (way.class == RoadClass::Road && way.wealth >= 80));
    let mid_row = (rows.0 + rows.1 + 1) as f64 * SQUARE_M / 2.0;
    // The banks as the map draws them when the terrain knows (review
    // 3.6-6: decks read the coarse surface and stood -40..+95 ft off the
    // refined banks).
    let bank = |a: i64| {
        let p = point(east_west, (a as f64 + 0.5) * SQUARE_M, mid_row);
        terrain
            .play_ft(super::square_of(p[0]), super::square_of(p[1]))
            .map_or_else(|| terrain.height_m(p[0], p[1]), |ft| f64::from(ft) * 0.3048)
    };
    let deck_m = bank(span.0).max(bank(span.1)) + if stone { 0.6 } else { 0.3 };
    let plan = CrossingPlan {
        id: l.id,
        kind: l.kind,
        way: wi,
        channel: l.channel,
        east_west,
        rows,
        water,
        span,
        deck_ft: m_to_ft(deck_m),
        stone,
        class: way.class,
        width_m: l.width_m,
    };
    let (lo_m, hi_m) = (
        span.0 as f64 * SQUARE_M - APPROACH_M,
        (span.1 + 1) as f64 * SQUARE_M + APPROACH_M,
    );
    // The straight's ends in the order the way meets them.
    let (from_m, to_m) = if sign > 0.0 {
        (lo_m, hi_m)
    } else {
        (hi_m, lo_m)
    };
    let line = Straight {
        from: point(east_west, from_m, mid_row),
        to: point(east_west, to_m, mid_row),
        axis: point(east_west, sign, 0.0),
        deck_m: bridge.then_some(deck_m),
    };
    let arcs = straighten(&mut way.dense, road, &line, terrain);
    Some((plan, arcs))
}

/// The straight run of a way over its crossing.
struct Straight {
    /// Where the way comes onto it.
    from: P,
    /// Where the way leaves it.
    to: P,
    /// Unit direction of travel.
    axis: P,
    /// Deck level of a bridge, metres; other crossings follow the ground.
    deck_m: Option<f64>,
}

/// The part of an approach a station lies on.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// The blend from the way's own curve onto the straight.
    Onto,
    /// The straight over the crossing.
    Straight,
    /// The blend back onto the way's curve.
    Off,
}

/// Replaces the way's stations around `hit` with blend → straight → blend.
/// Arc lengths outside the replaced stretch are untouched, so ruts and
/// milestones elsewhere do not move.
fn straighten(
    dense: &mut Dense,
    hit: curve::Hit,
    line: &Straight,
    terrain: &dyn Terrain,
) -> Option<(f64, f64)> {
    let &Straight {
        from,
        to,
        axis,
        deck_m,
    } = line;
    let span = dist(from, to);
    let blend = 10.0 + 0.25 * span;
    let back = dist(hit.foot, from);
    let fwd = dist(hit.foot, to);
    let (s_lo, s_hi) = (hit.s - back - blend, hit.s + fwd + blend);
    let ri = dense.runs.iter().position(|r| {
        r.first().is_some_and(|a| a.s <= hit.s) && r.last().is_some_and(|b| b.s >= hit.s)
    })?;
    let run = &dense.runs[ri];
    let lo = run.iter().rposition(|st| st.s <= s_lo).unwrap_or(0);
    let hi = run
        .iter()
        .position(|st| st.s >= s_hi)
        .unwrap_or(run.len() - 1);
    if hi <= lo + 1 {
        return None;
    }
    let tan = |i: usize| {
        let (a, b) = (
            run[i.saturating_sub(1)].p,
            run[(i + 1).min(run.len() - 1)].p,
        );
        unit(sub(b, a))
    };
    let (a, b) = (run[lo], run[hi]);
    let onto = hermite(a.p, tan(lo), from, axis);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // bounded counts
    let n = ((span / curve::STEP_M).ceil() as u32).max(1);
    let straight = (1..=n).map(|k| curve::lerp(from, to, f64::from(k) / f64::from(n)));
    let off = hermite(to, axis, b.p, tan(hi));
    let pts: Vec<(P, Part)> = onto
        .into_iter()
        .map(|p| (p, Part::Onto))
        .chain(straight.map(|p| (p, Part::Straight)))
        .chain(off.into_iter().map(|p| (p, Part::Off)))
        .collect();
    // Chord length from `a` to each point, 0 for `a` itself.
    let mut chord = vec![0.0];
    let (mut at, mut prev) = (0.0, a.p);
    for (p, _) in &pts {
        at += dist(prev, *p);
        chord.push(at);
        prev = *p;
    }
    let total = at.max(1e-9);
    let count = |parts: &[Part]| pts.iter().filter(|x| parts.contains(&x.1)).count();
    let onto_end = chord[count(&[Part::Onto])];
    let off_start = chord[count(&[Part::Onto, Part::Straight])];
    let mut fresh = vec![a];
    for (&(p, part), &c) in pts.iter().zip(&chord[1..]) {
        let z = match (deck_m, part) {
            (None, _) => terrain.height_m(p[0], p[1]),
            (Some(deck), Part::Onto) => a.z + (deck - a.z) * (c / onto_end.max(1e-9)).min(1.0),
            (Some(deck), Part::Straight) => deck,
            (Some(deck), Part::Off) => {
                let t = (c - off_start) / (total - off_start).max(1e-9);
                deck + (b.z - deck) * t.clamp(0.0, 1.0)
            }
        };
        fresh.push(Station {
            p,
            s: a.s + (b.s - a.s) * (c / total),
            z,
        });
    }
    dense.splice(ri, lo..=hi, fresh);
    Some((a.s, b.s))
}
