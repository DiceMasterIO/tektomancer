//! Posed sprites: an asset's image scaled, thinned, transposed, mirrored
//! and turned once per pose, and queued as a stamp at its place.

use super::stamp::{Op, Stamp};
use crate::catalog::{Asset, Layer};
use crate::library::Library;
use crate::raster::Rgba;
use std::collections::BTreeMap;
use std::sync::Arc;

/// How a sprite is drawn: quarter turns, mirror, scale in percent of the
/// footprint and diagonal transpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Pose {
    pub(super) turns: u8,
    pub(super) mirror: bool,
    pub(super) scale_pct: u8,
    pub(super) transpose: bool,
    pub(super) thin: Thin,
}

/// How a wall piece is thinned for an interior partition that has no
/// dedicated `<kit>_partition` art.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Thin {
    /// Drawn as painted.
    No,
    /// An edge piece: the band squeezed towards its centre line.
    Band,
    /// A joint: shrunk about its vertex.
    Joint,
}

/// Thickness of a squeezed partition piece, percent of the kit's band.
pub const PARTITION_PCT: u32 = 50;

impl Pose {
    /// Turned and mirrored only.
    pub(super) fn turned(turns: u8, mirror: bool) -> Self {
        Self {
            turns: turns % 4,
            mirror,
            scale_pct: 100,
            transpose: false,
            thin: Thin::No,
        }
    }
}

/// Scaled, transposed, mirrored and rotated sprites, cached by id and pose.
pub(super) struct Sprites<'a> {
    lib: &'a Library,
    pub(super) ppsq: u32,
    cache: BTreeMap<(String, Pose), Arc<Rgba>>,
}

impl<'a> Sprites<'a> {
    pub(super) fn new(lib: &'a Library, ppsq: u32) -> Self {
        Self {
            lib,
            ppsq,
            cache: BTreeMap::new(),
        }
    }

    pub(super) fn get(&mut self, a: &Asset, pose: Pose) -> Option<Arc<Rgba>> {
        let key = (a.id.clone(), pose);
        if let Some(hit) = self.cache.get(&key) {
            return Some(Arc::clone(hit));
        }
        let src = self.lib.image(&a.id)?;
        let px = |squares: u32| (squares * self.ppsq * u32::from(pose.scale_pct) + 50) / 100;
        let mut img = src.resized(px(a.footprint.w).max(1), px(a.footprint.h).max(1));
        let thin = |v: u32| (v * PARTITION_PCT).div_ceil(100);
        match pose.thin {
            Thin::No => {}
            Thin::Band => img = img.inset(img.width, thin(img.height)),
            Thin::Joint => img = img.inset(thin(img.width), thin(img.height)),
        }
        if pose.transpose {
            img = img.transposed();
        }
        if pose.mirror {
            img = img.mirrored();
        }
        let img = Arc::new(img.rotated(pose.turns));
        self.cache.insert(key, Arc::clone(&img));
        Some(img)
    }

    /// Queues `a` at top-left pixel `at`.
    pub(super) fn push(&mut self, ops: &mut Vec<Op>, a: &Asset, pose: Pose, at: (i64, i64)) {
        if let Some(sprite) = self.get(a, pose) {
            ops.push(Op {
                stamp: stamp_of(a, self.ppsq, pose.scale_pct),
                sprite,
                ox: at.0,
                oy: at.1,
            });
        }
    }

    /// Queues placement sprite `a` drawn at `pose` with its anchor at
    /// `(x, y)` squares. A scaled sprite is posed only on a square
    /// footprint anchored at its centre, so it is centred on `(x, y)`.
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    pub(super) fn place(&mut self, ops: &mut Vec<Op>, a: &Asset, pose: Pose, (x, y): (f32, f32)) {
        if pose.scale_pct == 100 {
            let at = anchor_origin(a, x, y, pose.turns, pose.mirror, self.ppsq);
            self.push(ops, a, pose, at);
            return;
        }
        let Some(sprite) = self.get(a, pose) else {
            return;
        };
        let s = self.ppsq as f32;
        let at = (
            (x * s - sprite.width as f32 / 2.0).round() as i64,
            (y * s - sprite.height as f32 / 2.0).round() as i64,
        );
        self.push(ops, a, pose, at);
    }
}

/// Swept shadows are capped at this height (ft): about two-thirds of a
/// square, so tall walls and cranes do not smear across the map.
const SWEEP_CAP_FT: u16 = 12;

/// Top-left pixel of a sprite whose anchor lands at `(x, y)` squares.
#[allow(clippy::cast_possible_truncation)] // rounded map positions
fn anchor_origin(a: &Asset, x: f32, y: f32, turns: u8, mirror: bool, ppsq: u32) -> (i64, i64) {
    let (ax, ay, ..) = a.posed_anchor(turns, mirror);
    let s = ppsq as f32;
    (((x - ax) * s).round() as i64, ((y - ay) * s).round() as i64)
}

/// What `a` drawn at `scale_pct` percent adds to the lighting buffers: its
/// swept-shadow height and crown radius follow the scale.
pub(super) fn stamp_of(a: &Asset, ppsq: u32, scale_pct: u8) -> Stamp {
    let canopy = a.layer == Layer::Canopy;
    let pct = i32::from(scale_pct);
    let height = (a.casts_shadow && !canopy)
        .then_some(i32::from(a.height_ft.min(SWEEP_CAP_FT)) * 256 * pct / 100);
    // A crown's shadow is offset by about 0.45 of its radius along the
    // sun's diagonal (0.32 of the radius on each axis).
    let radius = i64::from(a.footprint.w.min(a.footprint.h) * ppsq) * i64::from(pct) / 200;
    Stamp {
        height,
        occludes: a.casts_shadow && matches!(a.layer, Layer::Prop | Layer::Wall),
        crown: (a.casts_shadow && canopy).then_some(radius * 32 / 100),
    }
}
