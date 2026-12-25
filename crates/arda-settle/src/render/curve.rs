//! Text set along a curve: a river's name, a mountain range's.

use super::font::Placed;
use super::labels::Rect;

/// A polyline with its arc lengths.
pub(super) struct Curve<'a> {
    path: &'a [(f32, f32)],
    /// Arc length at each point.
    lengths: Vec<f32>,
    total: f32,
}

/// Where a run of text may stand on a curve.
pub(super) struct Room {
    /// Least length of the curve, in lengths of the text.
    pub slack: f32,
    /// The text's first start, as a share of the length left over, and how
    /// much further along its last one is.
    pub from: f32,
    /// See `from`.
    pub span: f32,
    /// Most the curve may turn under the text, radians.
    pub max_bend: f32,
}

/// The stretch of a curve a run of text stands on.
#[derive(Clone, Copy)]
pub(super) struct Stretch {
    start: f32,
    len: f32,
    /// Set against the curve, so it still reads left to right.
    flip: bool,
    /// How far the glyphs stand off the line.
    lift: f32,
}

impl<'a> Curve<'a> {
    pub fn new(path: &'a [(f32, f32)]) -> Self {
        let mut lengths = vec![0.0];
        let mut total = 0.0;
        for s in path.windows(2) {
            total += ((s[1].0 - s[0].0).powi(2) + (s[1].1 - s[0].1).powi(2)).sqrt();
            lengths.push(total);
        }
        Self {
            path,
            lengths,
            total,
        }
    }

    /// Its whole length.
    pub fn total(&self) -> f32 {
        self.total
    }

    /// The point at arc length `s`.
    fn at(&self, s: f32) -> (f32, f32) {
        let k = self
            .lengths
            .partition_point(|&c| c <= s)
            .clamp(1, self.path.len().max(2) - 1);
        let (a, b) = (self.path[k - 1], self.path[k]);
        let seg = (self.lengths[k] - self.lengths[k - 1]).max(1e-6);
        let t = ((s - self.lengths[k - 1]) / seg).clamp(0.0, 1.0);
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
    }

    /// Total turning between arc lengths `s0` and `s1`, radians.
    fn bend(&self, s0: f32, s1: f32) -> f32 {
        let n = 8;
        let mut total = 0.0;
        let mut last: Option<f32> = None;
        for k in 0..=n {
            let s = s0 + (s1 - s0) * k as f32 / n as f32;
            let p = self.at((s - 3.0).max(0.0));
            let q = self.at(s + 3.0);
            let ang = (q.1 - p.1).atan2(q.0 - p.0);
            if let Some(l) = last {
                let mut d = ang - l;
                while d > std::f32::consts::PI {
                    d -= std::f32::consts::TAU;
                }
                while d < -std::f32::consts::PI {
                    d += std::f32::consts::TAU;
                }
                total += d.abs();
            }
            last = Some(ang);
        }
        total
    }

    /// Centre and baseline angle of glyph `g` of a run set on `on`.
    pub fn frame(&self, on: Stretch, g: &Placed) -> ((f32, f32), f32) {
        let mid = g.x + g.advance / 2.0;
        let s = if on.flip {
            on.start + on.len - mid
        } else {
            on.start + mid
        };
        let half = (g.advance / 2.0).max(2.0);
        let p = self.at((s - half).max(0.0));
        let q = self.at(s + half);
        let (mut dx, mut dy) = (q.0 - p.0, q.1 - p.1);
        if on.flip {
            (dx, dy) = (-dx, -dy);
        }
        let ang = dy.atan2(dx);
        let c = self.at(s);
        // Lift the glyph off the line, to its left-hand normal (above the
        // text's baseline).
        let n = (ang.sin(), -ang.cos());
        ((c.0 + n.0 * on.lift, c.1 + n.1 * on.lift), ang)
    }

    /// The straightest stretch near the middle where a run of `glyphs`,
    /// `len` long, stands with every glyph's box `free`; `None` when no
    /// stretch within `room` is.
    pub fn straightest(
        &self,
        (glyphs, len): (&[Placed], f32),
        (size, lift): (f32, f32),
        room: &Room,
        free: impl Fn(&Rect) -> bool,
    ) -> Option<Stretch> {
        if self.total < len * room.slack || glyphs.is_empty() {
            return None;
        }
        let steps = 24;
        let mut best: Option<(f32, Stretch)> = None;
        for k in 0..=steps {
            let t = k as f32 / steps as f32;
            let start = (self.total - len) * (room.from + room.span * t);
            let bend = self.bend(start, start + len);
            let score = bend + (t - 0.5).abs() * 0.4;
            if bend > room.max_bend || best.is_some_and(|b| b.0 <= score) {
                continue;
            }
            let flip = self.at(start + len).0 < self.at(start).0;
            let on = Stretch {
                start,
                len,
                flip,
                lift,
            };
            if glyphs
                .iter()
                .all(|g| free(&glyph_box(self.frame(on, g).0, size)))
            {
                best = Some((score, on));
            }
        }
        best.map(|(_, on)| on)
    }
}

/// The box a glyph centred at `c` keeps clear.
pub(super) fn glyph_box(c: (f32, f32), size: f32) -> Rect {
    Rect::around(c, size * 0.45)
}
