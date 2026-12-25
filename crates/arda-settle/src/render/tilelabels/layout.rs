//! Laying out one level: which names are shown, where each stands and what
//! it keeps clear.

use super::{Glyph, Item, Label, Labeler, Level, HALO_R, PAPER};
use crate::canvas::Rgb;
use crate::gazetteer::PlaceKind;
use crate::render::curve::{glyph_box, Curve, Room};
use crate::render::font::{Case, Face, Style};
use crate::render::labels::Rect;
use crate::render::mask::chaikin;
use std::collections::BTreeMap;

/// Water names are pale on a deep blue halo: they sit on sea and lake.
const WATER: Rgb = [226, 238, 250];
const WATER_HALO: Rgb = [18, 52, 100];
const INK: Rgb = [38, 28, 22];
const EARTH: Rgb = [92, 60, 40];
const WOOD: Rgb = [38, 82, 44];
const FEN: Rgb = [48, 98, 92];

/// Where a curved name may stand: names of areas nearly fill their curve.
const ROOM: Room = Room {
    slack: 1.02,
    from: 0.1,
    span: 0.8,
    max_bend: 1.2,
};

/// Spatial index of occupied boxes.
struct Taken {
    cell: f32,
    rects: Vec<Rect>,
    buckets: BTreeMap<(i64, i64), Vec<usize>>,
    world: (f32, f32),
}

impl Taken {
    fn range(&self, r: &Rect) -> (i64, i64, i64, i64) {
        let f = |v: f32| (v / self.cell).floor() as i64;
        (f(r.x0), f(r.y0), f(r.x1), f(r.y1))
    }

    fn reserve(&mut self, r: Rect) {
        let (a, b, c, d) = self.range(&r);
        let k = self.rects.len();
        self.rects.push(r);
        for y in b..=d {
            for x in a..=c {
                self.buckets.entry((x, y)).or_default().push(k);
            }
        }
    }

    fn free(&self, r: &Rect) -> bool {
        if r.x0 < 0.0 || r.y0 < 0.0 || r.x1 > self.world.0 || r.y1 > self.world.1 {
            return false;
        }
        let (a, b, c, d) = self.range(r);
        for y in b..=d {
            for x in a..=c {
                if let Some(list) = self.buckets.get(&(x, y)) {
                    if list.iter().any(|&k| self.rects[k].hits(r)) {
                        return false;
                    }
                }
            }
        }
        true
    }
}

/// How one kind of label looks.
struct Look {
    face: Face,
    case: Case,
    colour: Rgb,
    size: f32,
    /// Widest letter-spacing, em.
    spread: f32,
}

fn look(kind: PlaceKind, rank: u8, unit: f32) -> Look {
    let big = [27.0, 22.0, 18.0, 15.0, 12.5][usize::from(rank.clamp(1, 5)) - 1];
    let l = |face, case, colour, size, spread| Look {
        face,
        case,
        colour,
        size: size * unit,
        spread,
    };
    match kind {
        PlaceKind::Sea => l(Face::Italic, Case::AsIs, WATER, big, 0.9),
        PlaceKind::Bay | PlaceKind::Lake => l(Face::Italic, Case::AsIs, WATER, big, 0.5),
        PlaceKind::River => l(Face::Italic, Case::AsIs, WATER, big, 0.15),
        PlaceKind::Mountain => l(Face::Display, Case::SmallCaps, EARTH, big * 1.05, 0.7),
        PlaceKind::Forest => l(Face::Italic, Case::AsIs, WOOD, big, 0.6),
        PlaceKind::Marsh => l(Face::Italic, Case::AsIs, FEN, big, 0.5),
        PlaceKind::Island => l(Face::Regular, Case::AsIs, INK, big, 0.4),
        PlaceKind::Cape => l(Face::Italic, Case::AsIs, EARTH, big, 0.0),
        PlaceKind::City => l(Face::Bold, Case::Upper, INK, 17.0, 0.0),
        PlaceKind::Town => l(Face::Medium, Case::AsIs, INK, 14.0, 0.0),
        PlaceKind::Village => l(Face::Regular, Case::AsIs, INK, 12.0, 0.0),
        _ => l(Face::Regular, Case::AsIs, INK, 10.5, 0.0),
    }
}

/// The clearance a settlement's symbol takes. At page size the label's own
/// radii; above it (the coarse levels) the radii of the overview symbols
/// drawn at the same scale (`layers::symbol_r`).
fn symbol_r(kind: PlaceKind, unit: f32) -> f32 {
    if unit > 1.0 {
        let page = match kind {
            PlaceKind::City => 7.0,
            PlaceKind::Town => 4.4,
            PlaceKind::Village => 2.6,
            _ => 1.4,
        };
        return page * unit;
    }
    match kind {
        PlaceKind::City => 4.5,
        PlaceKind::Town => 3.6,
        PlaceKind::Village => 2.8,
        _ => 2.0,
    }
}

fn order_of(kind: PlaceKind) -> u8 {
    match kind {
        PlaceKind::Sea => 0,
        PlaceKind::Mountain => 1,
        PlaceKind::City => 2,
        PlaceKind::Town => 3,
        PlaceKind::Island | PlaceKind::Bay | PlaceKind::Lake | PlaceKind::Forest => 4,
        PlaceKind::River | PlaceKind::Marsh | PlaceKind::Cape => 5,
        _ => 6,
    }
}

impl Labeler {
    /// The names `keep` accepts of those shown from zoom `z` out, most
    /// important first, around the boxes in `blocked`.
    pub(super) fn lay_out(
        &self,
        px_per_m: f64,
        unit: f32,
        z: u8,
        blocked: &[Rect],
        keep: impl Fn(&Item) -> bool,
    ) -> Level {
        let world = (
            (self.world_m[0] * px_per_m) as f32,
            (self.world_m[1] * px_per_m) as f32,
        );
        let mut taken = Taken {
            cell: 96.0,
            rects: Vec::new(),
            buckets: BTreeMap::new(),
            world,
        };
        for r in blocked {
            taken.reserve(*r);
        }
        let mut shown: Vec<&Item> = self
            .items
            .iter()
            .filter(|i| i.min_zoom <= z && keep(i))
            .collect();
        shown.sort_by_key(|i| (i.rank, order_of(i.kind), i.order));
        let px = |p: [i64; 2]| {
            (
                (p[0] as f64 * px_per_m) as f32,
                (p[1] as f64 * px_per_m) as f32,
            )
        };
        for i in shown.iter().filter(|i| i.kind.is_settlement()) {
            let (x, y) = px(i.anchor);
            taken.reserve(Rect::around((x, y), symbol_r(i.kind, unit)));
        }
        let mut labels = Vec::new();
        for i in shown {
            let placed = if i.kind.is_settlement() || i.kind == PlaceKind::Cape {
                self.beside(i, px(i.anchor), unit, &mut taken)
            } else {
                self.spread(i, &px, (px_per_m, unit), &mut taken)
            };
            labels.extend(placed);
        }
        Level { labels, unit }
    }

    /// A name beside a point: the eight positions around it.
    fn beside(&self, i: &Item, at_px: (f32, f32), unit: f32, taken: &mut Taken) -> Option<Label> {
        let lk = look(i.kind, i.rank, unit);
        let style = Style::new(lk.face, lk.size).cased(lk.case);
        let (glyphs, w) = self.fonts.layout(&style, &i.name);
        let cap = self.fonts.cap_height(&style);
        let h = cap + self.fonts.descent(&style) * 0.55 + lk.size * 0.12;
        let r = symbol_r(i.kind, unit);
        let g = r + 2.0 + lk.size * 0.12;
        let d = g * 0.72;
        let (ax, ay) = at_px;
        let mid = ay - h / 2.0;
        let spots = [
            (ax + g, mid),
            (ax + d, ay - d - h),
            (ax + d, ay + d),
            (ax - g - w, mid),
            (ax - d - w, ay - d - h),
            (ax - d - w, ay + d),
            (ax - w / 2.0, ay - g - h),
            (ax - w / 2.0, ay + g),
        ];
        let pad = HALO_R * 0.6;
        let (x, y) = spots.into_iter().find(|&(x, y)| {
            taken.free(&Rect::at(x - pad, y - pad, w + 2.0 * pad, h + 2.0 * pad))
        })?;
        taken.reserve(Rect::at(x - pad, y - pad, w + 2.0 * pad, h + 2.0 * pad));
        let baseline = y + cap + lk.size * 0.06;
        let run: Vec<Glyph> = glyphs
            .iter()
            .map(|p| Glyph {
                placed: *p,
                at: (x + p.x, baseline),
                angle: 0.0,
            })
            .collect();
        Some(label(lk.face, lk.colour, run, Rect::at(x, y, w, h)))
    }

    /// An area name spread along its path, or across its extent.
    fn spread(
        &self,
        i: &Item,
        px: &dyn Fn([i64; 2]) -> (f32, f32),
        (px_per_m, unit): (f64, f32),
        taken: &mut Taken,
    ) -> Option<Label> {
        let lk = look(i.kind, i.rank, unit);
        let ext = (
            (i.extent[2] - i.extent[0]) as f64 * px_per_m,
            (i.extent[3] - i.extent[1]) as f64 * px_per_m,
        );
        let natural = |size: f32| {
            self.fonts
                .width(&Style::new(lk.face, size).cased(lk.case), &i.name)
        };
        let n = i.name.chars().count().max(2) as f32;
        let path: Option<Vec<(f32, f32)>> = i.path.as_ref().map(|p| {
            let pts: Vec<(f32, f32)> = p.iter().map(|&m| px(m)).collect();
            if i.kind == PlaceKind::River {
                chaikin(&pts, 3)
            } else {
                chaikin(&pts, 2)
            }
        });
        let reach = |len: f32| -> Option<(f32, f32)> {
            // Size and tracking so the name fills about 70% of `len`.
            let mut size = lk.size;
            if natural(size) > len * 0.95 {
                size *= len * 0.95 / natural(size);
                if size < lk.size * 0.6 {
                    return None;
                }
            }
            let free = (len * 0.7 - natural(size)).max(0.0);
            Some((size, (free / (n - 1.0) / size).min(lk.spread)))
        };
        let style =
            |size: f32, tracking: f32| Style::new(lk.face, size).tracked(tracking).cased(lk.case);
        if let Some(path) = path.filter(|p| p.len() >= 2) {
            let curve = Curve::new(&path);
            if let Some((size, tracking)) = reach(curve.total()) {
                let lift = if i.kind == PlaceKind::River {
                    size * 0.55
                } else {
                    0.0
                };
                let set = self.along(
                    &style(size, tracking),
                    lk.colour,
                    &i.name,
                    &curve,
                    lift,
                    taken,
                );
                if set.is_some() {
                    return set;
                }
            }
        }
        if i.kind == PlaceKind::River || i.kind == PlaceKind::Mountain {
            return None;
        }
        // Across the extent, centred on the anchor.
        let (ax, ay) = px(i.anchor);
        let width = ext.0 as f32;
        let fit = reach(width.max(1.0));
        let (size, tracking) = match fit {
            Some(f) => f,
            None => return self.beside(i, (ax, ay), unit, taken),
        };
        let style = style(size, tracking);
        let (glyphs, w) = self.fonts.layout(&style, &i.name);
        let cap = self.fonts.cap_height(&style);
        for k in [0.0_f32, -1.0, 1.0, -2.0, 2.0] {
            let y = ay + k * size * 1.3;
            let baseline = y + cap / 2.0;
            let x = ax - w / 2.0;
            let boxes: Vec<Rect> = glyphs
                .iter()
                .map(|p| {
                    Rect::at(
                        x + p.x,
                        baseline - cap,
                        p.advance.max(size * 0.3),
                        cap * 1.3,
                    )
                })
                .collect();
            if boxes.iter().all(|b| taken.free(b)) {
                for b in &boxes {
                    taken.reserve(*b);
                }
                let run = glyphs
                    .iter()
                    .map(|p| Glyph {
                        placed: *p,
                        at: (x + p.x, baseline),
                        angle: 0.0,
                    })
                    .collect();
                let bounds = Rect::at(x, baseline - cap, w, cap * 1.4);
                return Some(label(lk.face, lk.colour, run, bounds));
            }
        }
        None
    }

    /// Curved text along a path, on the straightest free stretch near its
    /// middle.
    fn along(
        &self,
        style: &Style,
        colour: Rgb,
        text: &str,
        curve: &Curve<'_>,
        lift: f32,
        taken: &mut Taken,
    ) -> Option<Label> {
        let (glyphs, len) = self.fonts.layout(style, text);
        let size = style.size;
        let on = curve.straightest((&glyphs, len), (size, lift), &ROOM, |r| taken.free(r))?;
        let mut run = Vec::new();
        let mut bounds: Option<Rect> = None;
        for g in glyphs {
            let (at, angle) = curve.frame(on, &g);
            run.push(Glyph {
                placed: g,
                at,
                angle: if angle == 0.0 { 1e-6 } else { angle },
            });
            let b = glyph_box(at, size);
            taken.reserve(b);
            bounds = Some(bounds.map_or(b, |a| Rect {
                x0: a.x0.min(b.x0),
                y0: a.y0.min(b.y0),
                x1: a.x1.max(b.x1),
                y1: a.y1.max(b.y1),
            }));
        }
        Some(label(style.face, colour, run, bounds?))
    }
}

fn label(face: Face, colour: Rgb, glyphs: Vec<Glyph>, b: Rect) -> Label {
    let halo = if colour == WATER { WATER_HALO } else { PAPER };
    let m = HALO_R + 4.0;
    Label {
        face,
        colour,
        halo,
        glyphs,
        bounds: Rect {
            x0: b.x0 - m - 8.0,
            y0: b.y0 - m - 8.0,
            x1: b.x1 + m + 8.0,
            y1: b.y1 + m + 8.0,
        },
    }
}
