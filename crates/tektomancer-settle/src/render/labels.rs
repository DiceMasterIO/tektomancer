//! Label placement: a greedy candidate-position placer (Imhof's order of
//! preference) with halos, plus text along a curve for rivers.
//!
//! Labels are placed most important first. A point label tries eight
//! positions around its symbol (right, upper right, lower right, left,
//! upper left, lower left, above, below) and takes the first whose box
//! overlaps no placed label, no symbol and no page furniture; a label with
//! no free position is left out, unless it is forced (cities).

use super::curve::{glyph_box, Curve, Room};
use super::font::{Fonts, Style};
use super::mask::Mask;
use crate::canvas::{Canvas, Rgb};

/// An axis-aligned box, pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left.
    pub x0: f32,
    /// Top.
    pub y0: f32,
    /// Right.
    pub x1: f32,
    /// Bottom.
    pub y1: f32,
}

impl Rect {
    /// A box from its corner and size.
    #[must_use]
    pub fn at(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            x0: x,
            y0: y,
            x1: x + w,
            y1: y + h,
        }
    }

    /// A square around a point.
    #[must_use]
    pub fn around(c: (f32, f32), r: f32) -> Self {
        Self::at(c.0 - r, c.1 - r, 2.0 * r, 2.0 * r)
    }

    /// Whether two boxes overlap.
    pub(super) fn hits(&self, o: &Self) -> bool {
        self.x0 < o.x1 && o.x0 < self.x1 && self.y0 < o.y1 && o.y0 < self.y1
    }
}

/// One line of a label.
#[derive(Debug, Clone)]
pub struct Line {
    /// Text.
    pub text: String,
    /// Look.
    pub style: Style,
    /// Colour.
    pub color: Rgb,
}

/// Something ready to composite: text masks over a halo.
#[derive(Debug, Clone)]
pub struct Ink {
    /// Halo coverage.
    pub halo: Mask,
    /// Text coverage and colour per line.
    pub text: Vec<(Mask, Rgb)>,
    /// Text opacity.
    pub opacity: f32,
}

/// Where a curved label may stand: on a curve well longer than itself.
const ROOM: Room = Room {
    slack: 1.3,
    from: 0.15,
    span: 0.7,
    max_bend: 0.9,
};

/// Placed labels, symbols and furniture that later labels must avoid.
pub struct Placer<'f> {
    fonts: &'f Fonts,
    taken: Vec<Rect>,
    width: f32,
    height: f32,
    /// Halo radius, pixels.
    pub halo_r: f32,
}

/// Horizontal alignment of a label block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Align {
    Left,
    Centre,
    Right,
}

impl<'f> Placer<'f> {
    /// A placer over a `width × height` page.
    #[must_use]
    pub fn new(fonts: &'f Fonts, width: f32, height: f32, halo_r: f32) -> Self {
        Self {
            fonts,
            taken: Vec::new(),
            width,
            height,
            halo_r,
        }
    }

    /// The boxes already taken.
    #[must_use]
    pub fn taken(&self) -> &[Rect] {
        &self.taken
    }

    /// Marks a box as occupied.
    pub fn reserve(&mut self, r: Rect) {
        self.taken.push(r);
    }

    /// Whether a box is on the page and clear.
    #[must_use]
    pub fn free(&self, r: &Rect) -> bool {
        r.x0 >= 0.0
            && r.y0 >= 0.0
            && r.x1 <= self.width
            && r.y1 <= self.height
            && !self.taken.iter().any(|t| t.hits(r))
    }

    /// Line heights (box height, baseline offset) and the block width.
    fn metrics(&self, lines: &[Line]) -> (Vec<(f32, f32)>, f32) {
        let mut out = Vec::new();
        let mut w: f32 = 0.0;
        for l in lines {
            let cap = self.fonts.cap_height(&l.style);
            let desc = self.fonts.descent(&l.style) * 0.55;
            out.push((cap + desc + l.style.size * 0.12, cap + l.style.size * 0.06));
            w = w.max(self.fonts.width(&l.style, &l.text));
        }
        (out, w)
    }

    /// Places a point label beside a symbol of radius `r` at `anchor`.
    pub fn point(
        &mut self,
        lines: &[Line],
        anchor: (f32, f32),
        r: f32,
        force: bool,
    ) -> Option<Ink> {
        let (m, w) = self.metrics(lines);
        let h: f32 = m.iter().map(|l| l.0).sum();
        let first = m.first().map_or(0.0, |l| l.0);
        let g = r + 2.0 + lines.first().map_or(0.0, |l| l.style.size * 0.12);
        let d = g * 0.72;
        let (ax, ay) = anchor;
        let mid = ay - first / 2.0;
        let candidates = [
            (ax + g, mid, Align::Left),
            (ax + d, ay - d - h, Align::Left),
            (ax + d, ay + d, Align::Left),
            (ax - g - w, mid, Align::Right),
            (ax - d - w, ay - d - h, Align::Right),
            (ax - d - w, ay + d, Align::Right),
            (ax - w / 2.0, ay - g - h, Align::Centre),
            (ax - w / 2.0, ay + g, Align::Centre),
        ];
        let pad = self.halo_r * 0.6;
        let boxed = |x: f32, y: f32| Rect::at(x - pad, y - pad, w + 2.0 * pad, h + 2.0 * pad);
        let pick = candidates
            .iter()
            .find(|&&(x, y, _)| self.free(&boxed(x, y)))
            .copied()
            .or(force.then_some(candidates[0]))?;
        let (x, y, align) = pick;
        self.reserve(boxed(x, y));
        Some(self.ink(lines, &m, x, y, w, align))
    }

    /// Places a label centred on `c` if it is free (or `force`).
    pub fn centred(&mut self, lines: &[Line], c: (f32, f32), force: bool) -> Option<Ink> {
        let (m, w) = self.metrics(lines);
        let h: f32 = m.iter().map(|l| l.0).sum();
        let (x, y) = (c.0 - w / 2.0, c.1 - h / 2.0);
        let r = Rect::at(x, y, w, h);
        if !force && !self.free(&r) {
            return None;
        }
        self.reserve(r);
        Some(self.ink(lines, &m, x, y, w, Align::Centre))
    }

    fn ink(&self, lines: &[Line], m: &[(f32, f32)], x: f32, y: f32, w: f32, a: Align) -> Ink {
        let h: f32 = m.iter().map(|l| l.0).sum();
        let pad = 4;
        let x0 = x.floor() as i64 - pad;
        let y0 = y.floor() as i64 - pad;
        let (bw, bh) = (w.ceil() as usize + 10, h.ceil() as usize + 10);
        let mut text = Vec::new();
        let mut union = Mask::new(x0, y0, bw, bh);
        let mut top = y;
        for (l, &(lh, base)) in lines.iter().zip(m) {
            let lw = self.fonts.width(&l.style, &l.text);
            let lx = match a {
                Align::Left => x,
                Align::Centre => x + (w - lw) / 2.0,
                Align::Right => x + w - lw,
            };
            let mut mask = Mask::new(x0, y0, bw, bh);
            self.fonts
                .draw(&mut mask, &l.style, &l.text, lx, top + base);
            for (u, &v) in union.a.iter_mut().zip(&mask.a) {
                *u = u.max(v);
            }
            text.push((mask, l.color));
            top += lh;
        }
        Ink {
            halo: union.dilate(self.halo_r),
            text,
            opacity: 1.0,
        }
    }

    /// Sets a label along a curve (a river), reading left to right and
    /// standing just above it, on the straightest free stretch near the
    /// middle. Returns `None` when no stretch is long, straight and free.
    pub fn along(&mut self, line: &Line, path: &[(f32, f32)], lift: f32) -> Option<Ink> {
        let (glyphs, len) = self.fonts.layout(&line.style, &line.text);
        let size = line.style.size;
        let curve = Curve::new(path);
        let on = curve.straightest((&glyphs, len), (size, lift), &ROOM, |r| self.free(r))?;
        let mut boxes = Vec::new();
        let (xs, ys): (Vec<f32>, Vec<f32>) = path.iter().copied().unzip();
        let x0 = xs.iter().copied().fold(f32::INFINITY, f32::min).floor() as i64 - 40;
        let y0 = ys.iter().copied().fold(f32::INFINITY, f32::min).floor() as i64 - 40;
        let x1 = xs.iter().copied().fold(f32::NEG_INFINITY, f32::max).ceil() as i64 + 40;
        let y1 = ys.iter().copied().fold(f32::NEG_INFINITY, f32::max).ceil() as i64 + 40;
        let mut mask = Mask::new(
            x0,
            y0,
            usize::try_from(x1 - x0).unwrap_or(0),
            usize::try_from(y1 - y0).unwrap_or(0),
        );
        for g in &glyphs {
            let (c, ang) = curve.frame(on, g);
            boxes.push(glyph_box(c, size));
            self.fonts
                .glyph_rotated(&mut mask, line.style.face, g, c, ang, size * 0.3);
        }
        for b in boxes {
            self.reserve(b);
        }
        Some(Ink {
            halo: mask.dilate(self.halo_r * 0.8),
            text: vec![(mask, line.color)],
            opacity: 1.0,
        })
    }
}

/// Composites inks onto the canvas: every halo first, then the text.
pub fn paint(c: &mut Canvas, inks: &[Ink], halo: Rgb, halo_opacity: f32) {
    for i in inks {
        c.paint(&i.halo, halo, halo_opacity * i.opacity);
    }
    for i in inks {
        for (m, col) in &i.text {
            c.paint(m, *col, i.opacity);
        }
    }
}
