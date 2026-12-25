//! Smooth centrelines: world polylines become quadratic B-spline pieces
//! (optionally with a switchback wave), sampled at a fixed step into dense
//! stations that carry arc length and design height.
//!
//! Every piece depends only on three consecutive polyline vertices and is
//! sampled at a resolution fixed by its own geometry, so a window never
//! changes the curve: two windows sharing a road sample it identically
//! (goal 46, `mockup-artifact.md` "Inside a cell": linear features must
//! leave one block exactly where they enter the next).

use std::ops::RangeInclusive;
use tektomancer_ids::plane::{bounds, dot, foot, sub};

pub use crate::zig::Zig;
pub use tektomancer_ids::plane::{dist, lerp, unit, P};

/// Dense sampling step along a piece, metres.
pub const STEP_M: f64 = 0.5;

/// The geometric shape of a piece before any switchback wave.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// A straight run.
    Line(P, P),
    /// A quadratic Bézier from edge midpoint to edge midpoint, with the
    /// polyline vertex as control point (a uniform quadratic B-spline).
    Quad(P, P, P),
}

impl Shape {
    /// Position at `t` in `0..=1`.
    #[must_use]
    pub fn at(&self, t: f64) -> P {
        match *self {
            Self::Line(a, b) => lerp(a, b, t),
            Self::Quad(a, c, b) => {
                let u = 1.0 - t;
                [
                    u * u * a[0] + 2.0 * u * t * c[0] + t * t * b[0],
                    u * u * a[1] + 2.0 * u * t * c[1] + t * t * b[1],
                ]
            }
        }
    }

    /// Derivative at `t` (not normalised).
    #[must_use]
    pub fn tangent(&self, t: f64) -> P {
        match *self {
            Self::Line(a, b) => sub(b, a),
            Self::Quad(a, c, b) => [
                2.0 * (1.0 - t) * (c[0] - a[0]) + 2.0 * t * (b[0] - c[0]),
                2.0 * (1.0 - t) * (c[1] - a[1]) + 2.0 * t * (b[1] - c[1]),
            ],
        }
    }

    /// End points.
    #[must_use]
    pub fn ends(&self) -> (P, P) {
        match *self {
            Self::Line(a, b) | Self::Quad(a, _, b) => (a, b),
        }
    }
}

/// One piece of a centreline with its design heights and arc length.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// Geometry.
    pub shape: Shape,
    /// Optional switchback wave.
    pub zig: Option<Zig>,
    /// Design height at the start, metres.
    pub z0: f64,
    /// Design height at the end, metres.
    pub z1: f64,
    /// Arc length at the start of the piece, metres.
    pub s0: f64,
    /// Arc length of the piece, metres.
    pub len: f64,
    /// Sample count (fixed by the geometry).
    pub samples: u32,
}

/// A dense centreline sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Station {
    /// Position.
    pub p: P,
    /// Arc length from the start of the way, metres.
    pub s: f64,
    /// Design height, metres.
    pub z: f64,
}

/// Position on a (possibly waved) shape.
///
/// The wave ([`Zig`]) is laid square to the piece's chord, not its local
/// tangent, so a wave on a tight corner never folds into loops (review
/// 2026-10-15, gallery 07).
#[must_use]
pub fn wave_at(shape: &Shape, zig: Option<Zig>, t: f64) -> P {
    let base = shape.at(t);
    match zig {
        None => base,
        Some(z) => {
            let (a, b) = shape.ends();
            let d = unit(sub(b, a));
            let o = z.offset(t);
            [base[0] - d[1] * o, base[1] + d[0] * o]
        }
    }
}

/// Smallest turning radius of a waved shape sampled at `n` points,
/// metres (infinite for a straight run).
#[must_use]
pub fn min_radius(shape: &Shape, zig: Option<Zig>, n: u32) -> f64 {
    let n = n.max(2);
    let mut best = f64::INFINITY;
    let mut p0 = wave_at(shape, zig, 0.0);
    let mut p1 = wave_at(shape, zig, 1.0 / f64::from(n));
    for k in 2..=n {
        let p2 = wave_at(shape, zig, f64::from(k) / f64::from(n));
        let (lu, lv) = (dist(p0, p1), dist(p1, p2));
        if lu > 1e-9 && lv > 1e-9 {
            let c = (dot(sub(p1, p0), sub(p2, p1)) / (lu * lv)).clamp(-1.0, 1.0);
            let turn = tektomancer_ids::pmath::acos(c);
            if turn > 1e-12 {
                best = best.min(0.5 * (lu + lv) / turn);
            }
        }
        (p0, p1) = (p1, p2);
    }
    best
}

/// Polyline length of a waved shape at `n` samples.
#[must_use]
pub fn wave_len(shape: &Shape, zig: Option<Zig>, n: u32) -> f64 {
    let mut prev = wave_at(shape, zig, 0.0);
    let mut len = 0.0;
    for k in 1..=n {
        let q = wave_at(shape, zig, f64::from(k) / f64::from(n));
        len += dist(prev, q);
        prev = q;
    }
    len
}

impl Piece {
    /// Builds a piece, fixing its sample count and length.
    #[must_use]
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // bounded counts
    pub fn new(shape: Shape, zig: Option<Zig>, z0: f64, z1: f64) -> Self {
        let rough = wave_len(&shape, zig, 64 * zig.map_or(1, |z| z.legs.max(1)));
        let samples = ((rough / STEP_M).ceil() as u32).clamp(2, 1 << 20);
        let len = wave_len(&shape, zig, samples);
        Self {
            shape,
            zig,
            z0,
            z1,
            s0: 0.0,
            len,
            samples,
        }
    }

    /// Axis-aligned bounds, padded by the wave amplitude.
    #[must_use]
    pub fn bounds(&self) -> [f64; 4] {
        let b = match self.shape {
            Shape::Line(a, b) => bounds(&[a, b]),
            Shape::Quad(a, c, b) => bounds(&[a, c, b]),
        };
        let pad = self.zig.map_or(0.0, |z| z.amp.abs());
        [b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad]
    }

    /// Dense stations, heights linear in arc length (a constant grade).
    #[must_use]
    pub fn stations(&self) -> Vec<Station> {
        let mut out = Vec::with_capacity(self.samples as usize + 1);
        let mut prev = wave_at(&self.shape, self.zig, 0.0);
        let mut s = 0.0;
        for k in 0..=self.samples {
            let t = f64::from(k) / f64::from(self.samples);
            let p = wave_at(&self.shape, self.zig, t);
            s += dist(prev, p);
            prev = p;
            let f = if self.len > 0.0 { s / self.len } else { t };
            out.push(Station {
                p,
                s: self.s0 + s,
                z: self.z0 + (self.z1 - self.z0) * f,
            });
        }
        out
    }
}

/// The shapes of a polyline: a straight lead-in to the first edge midpoint,
/// a quadratic per interior vertex, and a straight lead-out.
#[must_use]
pub fn shapes(v: &[P]) -> Vec<Shape> {
    let mut pts: Vec<P> = Vec::with_capacity(v.len());
    for &p in v {
        if pts.last().is_none_or(|&q| dist(p, q) > 1e-9) {
            pts.push(p);
        }
    }
    match pts.len() {
        0 | 1 => Vec::new(),
        2 => vec![Shape::Line(pts[0], pts[1])],
        n => {
            let mid = |i: usize| lerp(pts[i], pts[i + 1], 0.5);
            let mut out = vec![Shape::Line(pts[0], mid(0))];
            out.extend((1..n - 1).map(|i| Shape::Quad(mid(i - 1), pts[i], mid(i))));
            out.push(Shape::Line(mid(n - 2), pts[n - 1]));
            out
        }
    }
}

/// The smooth centreline of a polyline (its [`shapes`], no switchback
/// wave), sampled about every `step_m` metres, both ends included: the
/// line a way is laid on wherever the ground is gentle and no crossing
/// straightens it, for layers that must follow the ways' roads (the
/// fields, review 3.5-10).
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // bounded counts
pub fn centreline(v: &[P], step_m: f64) -> Vec<P> {
    let mut out: Vec<P> = Vec::new();
    for shape in shapes(v) {
        let len = wave_len(&shape, None, 64);
        let n = ((len / step_m.max(STEP_M)).ceil() as u32).clamp(1, 1 << 16);
        for k in 0..=n {
            let p = shape.at(f64::from(k) / f64::from(n));
            if out.last().is_none_or(|&q| dist(p, q) > 1e-9) {
                out.push(p);
            }
        }
    }
    out
}

/// Cubic Hermite from `a` (direction `ta`) to `b` (direction `tb`),
/// sampled every [`STEP_M`], excluding `a` and including `b`.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // bounded counts
pub fn hermite(a: P, ta: P, b: P, tb: P) -> Vec<P> {
    let l = dist(a, b);
    let (ta, tb) = (unit(ta), unit(tb));
    let n = ((l * 1.3 / STEP_M).ceil() as u32).max(1);
    (1..=n)
        .map(|k| {
            let t = f64::from(k) / f64::from(n);
            let (t2, t3) = (t * t, t * t * t);
            let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
            let h10 = t3 - 2.0 * t2 + t;
            let h01 = -2.0 * t3 + 3.0 * t2;
            let h11 = t3 - t2;
            [
                h00 * a[0] + h10 * l * ta[0] + h01 * b[0] + h11 * l * tb[0],
                h00 * a[1] + h10 * l * ta[1] + h01 * b[1] + h11 * l * tb[1],
            ]
        })
        .collect()
}

/// The nearest point of a dense run to a query.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// Unsigned distance, metres.
    pub d: f64,
    /// Signed distance, positive to the right of travel (x east, y south).
    pub side: f64,
    /// Arc length at the foot point.
    pub s: f64,
    /// Design height at the foot point.
    pub z: f64,
    /// Unit direction of travel.
    pub dir: P,
    /// The foot point.
    pub foot: P,
}

/// Station runs chunked with bounds for fast nearest queries.
#[derive(Debug, Clone, Default)]
pub struct Dense {
    /// Contiguous runs of stations; change them with [`Dense::splice`], which
    /// keeps the chunks in step.
    pub runs: Vec<Vec<Station>>,
    /// Per chunk its run, its first station and its bounds.
    chunks: Vec<(usize, usize, [f64; 4])>,
}

/// Segments per chunk.
const CHUNK: usize = 32;

impl Dense {
    /// Whether the chunk index matches `runs` (a fresh build of it).
    #[cfg(test)]
    pub(crate) fn index_is_fresh(&self) -> bool {
        Dense::new(self.runs.clone()).chunks == self.chunks
    }

    /// Builds the chunk index over `runs`.
    #[must_use]
    pub fn new(runs: Vec<Vec<Station>>) -> Self {
        let mut chunks = Vec::new();
        for (r, run) in runs.iter().enumerate() {
            let mut i = 0;
            while i + 1 < run.len() {
                let j = (i + CHUNK).min(run.len() - 1);
                chunks.push((r, i, bounds(run[i..=j].iter().map(|st| &st.p))));
                i = j;
            }
        }
        Self { runs, chunks }
    }

    /// Replaces stations `range` of run `run` with `fresh` and rebuilds the
    /// index, so the next query sees them (review round 2 #35).
    pub fn splice(&mut self, run: usize, range: RangeInclusive<usize>, fresh: Vec<Station>) {
        let mut runs = std::mem::take(&mut self.runs);
        runs[run].splice(range, fresh);
        *self = Self::new(runs);
    }

    /// The nearest foot point within `reach` metres, if any.
    #[must_use]
    pub fn nearest(&self, q: P, reach: f64) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        for &(r, i0, b) in &self.chunks {
            let lim = best.map_or(reach, |h| h.d.min(reach));
            if q[0] < b[0] - lim || q[0] > b[2] + lim || q[1] < b[1] - lim || q[1] > b[3] + lim {
                continue;
            }
            let run = &self.runs[r];
            let i1 = (i0 + CHUNK).min(run.len() - 1);
            for i in i0..i1 {
                if let Some(h) = seg_hit(&run[i], &run[i + 1], q) {
                    if h.d <= reach && best.is_none_or(|b| h.d < b.d) {
                        best = Some(h);
                    }
                }
            }
        }
        best
    }
}

fn seg_hit(a: &Station, b: &Station, q: P) -> Option<Hit> {
    let v = sub(b.p, a.p);
    if dot(v, v) <= 1e-18 {
        return None;
    }
    let t = foot(q, a.p, b.p);
    let foot = lerp(a.p, b.p, t);
    let d = dist(q, foot);
    let dir = unit(v);
    // Right of travel in a y-south frame is the sign of dir × w.
    let cross = dir[0] * (q[1] - foot[1]) - dir[1] * (q[0] - foot[0]);
    Some(Hit {
        d,
        side: if cross >= 0.0 { d } else { -d },
        s: a.s + (b.s - a.s) * t,
        z: a.z + (b.z - a.z) * t,
        dir,
        foot,
    })
}
