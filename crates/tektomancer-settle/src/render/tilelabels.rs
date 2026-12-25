//! Map labels for the tile pyramid and the offline PNG: the gazetteer's
//! natural features (area names spread along the feature, in italic on
//! water) and the settlements, placed once per zoom level against the whole
//! level and then clipped to whatever window is drawn (logic/17 §labels).
//!
//! A level's layout is a pure function of the gazetteer, the settlements and
//! the zoom, so neighbouring tiles carry the same labels and a label that
//! crosses a tile edge is cut, not re-placed. Glyph coverage depends only on
//! global pixel coordinates, so tiles join exactly.
//!
//! Placement is greedy, most important first (rank, then kind, then id).
//! Settlement symbols are reserved first; a settlement name tries the eight
//! positions beside its symbol, an area name its feature's path (curved
//! text, letter-spaced to fill about 70% of it) or, with no path, the
//! anchor, nudged up or down until clear. Names that do not fit are left
//! out.

mod layout;

use super::font::{Face, Fonts, Placed};
use super::labels::Rect;
use super::mask::Mask;
use crate::canvas::Rgb;
use crate::error::SettleError;
use crate::gazetteer::{GazetteerFile, GazetteerItem, GazetteerList, PlaceKind};
use crate::model::Settlement;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
/// Halo colour.
pub const PAPER: Rgb = [250, 245, 230];
/// Halo opacity.
pub const HALO_OPACITY: f32 = 0.8;
/// Halo radius, pixels.
const HALO_R: f32 = 1.7;
/// Pixels a window grows by so halos join across its edge.
const PAD: i64 = 6;

/// What the finder knows about one thing to label.
#[derive(Debug, Clone)]
pub struct Item {
    /// Kind.
    pub kind: PlaceKind,
    /// Name.
    pub name: String,
    /// Anchor, metres.
    pub anchor: [i64; 2],
    /// Label path, metres.
    pub path: Option<Vec<[i64; 2]>>,
    /// Bounding box, metres.
    pub extent: [i64; 4],
    /// Importance, 1 to 5.
    pub rank: u8,
    /// First zoom at which it shows.
    pub min_zoom: u8,
    /// Tie-break: file position.
    pub order: u64,
}

/// One laid-out glyph.
#[derive(Debug, Clone, Copy)]
struct Glyph {
    placed: Placed,
    /// Pen position of an upright glyph; centre of a rotated one.
    at: (f32, f32),
    angle: f32,
}

/// One placed label.
#[derive(Debug, Clone)]
struct Label {
    face: Face,
    colour: Rgb,
    halo: Rgb,
    glyphs: Vec<Glyph>,
    /// Box of everything drawn, halo included.
    bounds: Rect,
}

/// A layout of one level.
#[derive(Debug, Clone, Default)]
pub struct Level {
    labels: Vec<Label>,
    /// The type scale the level was laid out at (0 for an empty level).
    unit: f32,
}

/// Coverage to composite: the halo, then the text.
pub struct Ink {
    /// Halo coverage.
    pub halo: Mask,
    /// Text coverage.
    pub text: Mask,
    /// Text colour.
    pub colour: Rgb,
    /// Halo colour.
    pub halo_colour: Rgb,
}

/// The labels of one world and their layouts, per zoom.
pub struct Labeler {
    fonts: Fonts,
    items: Vec<Item>,
    world_m: [f64; 2],
    longest_m: f64,
    levels: Mutex<BTreeMap<u8, Arc<Level>>>,
}

impl Labeler {
    /// Labels for a gazetteer and its settlements. `world_m` is the world's
    /// width and height; `longest_m` the side that spans 256 pixels at
    /// zoom 0.
    ///
    /// # Errors
    /// [`SettleError::Png`] if the embedded fonts fail to parse.
    pub fn new(
        file: &GazetteerFile,
        settlements: &[Settlement],
        world_m: [f64; 2],
        longest_m: f64,
    ) -> Result<Self, SettleError> {
        let list = crate::gazetteer::list(file, settlements, &crate::gazetteer::Filter::default());
        Self::from_list(&list, world_m, longest_m)
    }

    /// Labels for an already assembled list.
    ///
    /// # Errors
    /// [`SettleError::Png`] if the embedded fonts fail to parse.
    pub fn from_list(
        list: &GazetteerList,
        world_m: [f64; 2],
        longest_m: f64,
    ) -> Result<Self, SettleError> {
        let items = list
            .features
            .iter()
            .enumerate()
            .map(|(k, i)| match i {
                GazetteerItem::Feature(f) => Item {
                    kind: f.kind,
                    name: f.name.clone(),
                    anchor: f.anchor_m,
                    path: f.path_m.clone(),
                    extent: f.extent_m,
                    rank: f.rank,
                    min_zoom: f.min_zoom,
                    order: k as u64,
                },
                GazetteerItem::Point(p) => Item {
                    kind: p.kind,
                    name: p.name.clone(),
                    anchor: p.at_m,
                    path: None,
                    extent: [p.at_m[0], p.at_m[1], p.at_m[0], p.at_m[1]],
                    rank: p.rank,
                    min_zoom: p.min_zoom,
                    order: k as u64,
                },
            })
            .collect();
        Ok(Self {
            fonts: Fonts::new()?,
            items,
            world_m,
            longest_m,
            levels: Mutex::new(BTreeMap::new()),
        })
    }

    /// Metres per pixel at pyramid zoom `z`.
    #[must_use]
    pub fn metres_per_px(&self, z: u8) -> f64 {
        self.longest_m / (256.0 * f64::from(1_u32 << u32::from(z.min(24))))
    }

    /// Whether anything is labelled.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The layout of pyramid level `z`, made once.
    pub fn level(&self, z: u8) -> Arc<Level> {
        let mut levels = self.levels.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(levels.entry(z).or_insert_with(|| {
            let unit = super::scale::level_unit(z);
            Arc::new(self.lay_out(1.0 / self.metres_per_px(z), unit, z, &[], |_| true))
        }))
    }

    /// The layout for a whole image `width_px` pixels across that spans the
    /// world's width, for exports drawn on one image (the opt-in names of
    /// `/v1/overview.png`): the pyramid level whose scale is nearest the
    /// image's (a 4,096 pixel long edge is level 4), so it shows the same
    /// names at the same size as that level's tiles.
    #[must_use]
    pub fn level_for_width(&self, width_px: u32) -> Level {
        let px_per_m = f64::from(width_px) / self.world_m[0];
        let long_px = (self.longest_m * px_per_m).max(256.0);
        let z = (long_px / 256.0).log2().round().clamp(0.0, 24.0) as u8;
        let unit = super::scale::level_unit(z);
        self.lay_out(px_per_m, unit, z, &[], |_| true)
    }

    /// A layout at `px_per_m` for the offline page: every item `keep`
    /// accepts, around the boxes in `blocked`.
    pub fn level_at(
        &self,
        px_per_m: f64,
        unit: f32,
        blocked: &[Rect],
        keep: impl Fn(&Item) -> bool,
    ) -> Level {
        self.lay_out(px_per_m, unit, u8::MAX, blocked, keep)
    }

    /// The coverage of `level` inside the window at `origin` of `size`
    /// pixels, halos reaching in from outside included.
    #[must_use]
    pub fn inks(&self, level: &Level, origin: (i64, i64), size: (usize, usize)) -> Vec<Ink> {
        let (x0, y0) = (origin.0 - PAD, origin.1 - PAD);
        let (x1, y1) = (
            origin.0 + i64::try_from(size.0).unwrap_or(0) + PAD,
            origin.1 + i64::try_from(size.1).unwrap_or(0) + PAD,
        );
        let win = Rect::at(x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32);
        let mut out = Vec::new();
        for l in level.labels.iter().filter(|l| l.bounds.hits(&win)) {
            let (bx0, by0) = (
                (l.bounds.x0.floor() as i64).max(x0),
                (l.bounds.y0.floor() as i64).max(y0),
            );
            let (bx1, by1) = (
                (l.bounds.x1.ceil() as i64).min(x1),
                (l.bounds.y1.ceil() as i64).min(y1),
            );
            let mut m = Mask::new(
                bx0,
                by0,
                usize::try_from(bx1 - bx0).unwrap_or(0),
                usize::try_from(by1 - by0).unwrap_or(0),
            );
            for g in &l.glyphs {
                if g.angle == 0.0 {
                    self.fonts.glyph(&mut m, l.face, &g.placed, g.at.0, g.at.1);
                } else {
                    self.fonts.glyph_rotated(
                        &mut m,
                        l.face,
                        &g.placed,
                        g.at,
                        g.angle,
                        g.placed.size * 0.3,
                    );
                }
            }
            out.push(Ink {
                halo: m.dilate(HALO_R * level.unit.max(1.0)),
                text: m,
                colour: l.colour,
                halo_colour: l.halo,
            });
        }
        out
    }

    /// Draws `level`'s labels into an RGBA window (`size.0 × size.1`
    /// pixels at `origin`). Pixels with no alpha take the ink's alpha.
    pub fn draw_rgba(
        &self,
        level: &Level,
        origin: (i64, i64),
        size: (usize, usize),
        rgba: &mut [u8],
    ) {
        let inks = self.inks(level, origin, size);
        for i in &inks {
            blend(rgba, origin, size, &i.halo, i.halo_colour, HALO_OPACITY);
        }
        for i in &inks {
            blend(rgba, origin, size, &i.text, i.colour, 1.0);
        }
    }
}

fn blend(rgba: &mut [u8], origin: (i64, i64), size: (usize, usize), m: &Mask, c: Rgb, op: f32) {
    for y in 0..m.h {
        for x in 0..m.w {
            let a = m.a[y * m.w + x] * op;
            if a <= 0.0 {
                continue;
            }
            let (px, py) = (m.x0 + x as i64 - origin.0, m.y0 + y as i64 - origin.1);
            if px < 0 || py < 0 || px >= size.0 as i64 || py >= size.1 as i64 {
                continue;
            }
            let k = (py as usize * size.0 + px as usize) * 4;
            let a = a.min(1.0);
            let old_a = f32::from(rgba[k + 3]) / 255.0;
            // Over transparent ground the ink is its own colour.
            let t = if old_a <= 0.0 { 1.0 } else { a };
            for (ch, &v) in c.iter().enumerate() {
                let old = f32::from(rgba[k + ch]);
                rgba[k + ch] = (old + (f32::from(v) - old) * t).round().clamp(0.0, 255.0) as u8;
            }
            rgba[k + 3] = (old_a.max(a) * 255.0).round() as u8;
        }
    }
}
