//! Auto-crop, centre and fit cut-outs to `footprint × ppsq`.

// Sizes are bounded by image dimensions (u32), so casts are exact.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]

use crate::cleanup::{bbox, crop};
use crate::ops::resize;
use tektomancer_tactical::catalog::Footprint;
use tektomancer_tactical::Rgba;

/// Transparent margin kept inside the footprint, px (at least).
const MIN_PAD: u32 = 3;
/// Padding added around a crop before resampling, so the filter fades out.
const FILTER_PAD: u32 = 4;

/// A fitted image and what happened to it.
#[derive(Debug, Clone)]
pub struct Fitted {
    /// The image, exactly `footprint × ppsq`.
    pub img: Rgba,
    /// What was done.
    pub fixes: Vec<String>,
    /// What needs a look.
    pub flags: Vec<String>,
}

impl Fitted {
    /// The blank, flagged result of a cut-out with nothing opaque.
    fn nothing_left(tw: u32, th: u32) -> Self {
        Self {
            img: Rgba::new(tw, th),
            fixes: Vec::new(),
            flags: vec!["nothing left after background removal".into()],
        }
    }
}

/// How far an aspect ratio is from a target, as a ratio ≥ 1.
fn mismatch(a: f32, target: f32) -> f32 {
    (a / target).max(target / a)
}

fn aspect(img: &Rgba) -> f32 {
    img.width as f32 / img.height as f32
}

/// Turns `obj` a quarter when a non-square footprint matches it better that
/// way by more than the factor `bias`.
fn turn_to_match(
    obj: Rgba,
    fp: Footprint,
    target: f32,
    bias: f32,
    fixes: &mut Vec<String>,
) -> Rgba {
    let a = aspect(&obj);
    if fp.w == fp.h || mismatch(1.0 / a, target) * bias >= mismatch(a, target) {
        return obj;
    }
    fixes.push(format!(
        "turned 90° to match the {}x{} footprint",
        fp.w, fp.h
    ));
    obj.rotated(1)
}

/// Crops a cut-out to its silhouette, turns it a quarter if that matches
/// the footprint's aspect much better, and scales it (aspect kept) to fill
/// the footprint less a small margin, centred.
#[must_use]
pub fn fit_cutout(img: &Rgba, fp: Footprint, ppsq: u32, allow_turn: bool) -> Fitted {
    let (tw, th) = (fp.w * ppsq, fp.h * ppsq);
    let mut fixes = Vec::new();
    let mut flags = Vec::new();
    let Some(b) = bbox(img) else {
        return Fitted::nothing_left(tw, th);
    };
    let mut obj = crop(img, b);
    if (b.2 - b.0, b.3 - b.1) != (img.width, img.height) {
        fixes.push(format!(
            "cropped to the object ({}x{} of {}x{})",
            obj.width, obj.height, img.width, img.height
        ));
    }
    let target = tw as f32 / th as f32;
    if allow_turn {
        obj = turn_to_match(obj, fp, target, 1.25, &mut fixes);
    }
    let m = mismatch(aspect(&obj), target);
    if m > 1.6 {
        flags.push(format!(
            "object aspect {:.2} is far from the {}x{} footprint ({target:.2}); letterboxed, check the footprint",
            aspect(&obj),
            fp.w,
            fp.h
        ));
    }
    let scale = fill_scale(&obj, tw, th);
    if scale > 1.5 {
        flags.push(format!(
            "upscaled ×{scale:.1}: the source object is only {}x{} px",
            obj.width, obj.height
        ));
    }
    fixes.push(format!(
        "fitted to {tw}x{th} (scale {scale:.3}, Mitchell filter)"
    ));
    Fitted {
        img: scale_centred(&obj, scale, tw, th),
        fixes,
        flags,
    }
}

/// The scale at which `obj` fills a `tw × th` footprint less the margin.
fn fill_scale(obj: &Rgba, tw: u32, th: u32) -> f32 {
    let pad = MIN_PAD.max(tw.min(th) * 3 / 100);
    let (iw, ih) = (
        tw.saturating_sub(2 * pad).max(1),
        th.saturating_sub(2 * pad).max(1),
    );
    (iw as f32 / obj.width as f32).min(ih as f32 / obj.height as f32)
}

/// Scales `obj` by `scale` (Mitchell, with a filter margin) and centres it
/// on a transparent `tw × th` canvas.
fn scale_centred(obj: &Rgba, scale: f32, tw: u32, th: u32) -> Rgba {
    let padded = place_centred(obj, obj.width + 2 * FILTER_PAD, obj.height + 2 * FILTER_PAD);
    let pw = ((padded.width as f32 * scale).round() as u32).max(1);
    let ph = ((padded.height as f32 * scale).round() as u32).max(1);
    let scaled = resize(&padded, pw, ph, false);
    place_centred(&scaled, tw, th)
}

/// Below this share of the footprint (its larger side) a vegetation cut-out
/// is flagged as tiny.
const TINY_SHARE: f32 = 0.4;

/// Fits a vegetation cut-out keeping the size it was drawn at: the whole
/// source frame is scaled onto the footprint (aspect kept, the frame's
/// shorter fit wins), so a sapling drawn small in its frame stays smaller
/// than an old oak drawn filling its frame. The object is cropped to its
/// silhouette and centred, and it is shrunk if it would not fit inside the
/// footprint less the margin. Non-square footprints (fallen logs) have no
/// clear frame-to-footprint mapping and are fitted like any cut-out.
#[must_use]
pub fn fit_vegetation(img: &Rgba, fp: Footprint, ppsq: u32) -> Fitted {
    if fp.w != fp.h {
        return fit_cutout(img, fp, ppsq, true);
    }
    let (tw, th) = (fp.w * ppsq, fp.h * ppsq);
    let mut fixes = Vec::new();
    let mut flags = Vec::new();
    let Some(b) = bbox(img) else {
        return Fitted::nothing_left(tw, th);
    };
    let obj = crop(img, b);
    let frame = (tw as f32 / img.width as f32).min(th as f32 / img.height as f32);
    let fill = fill_scale(&obj, tw, th);
    let scale = frame.min(fill);
    if frame > fill {
        fixes.push(format!(
            "the object ({}x{} of a {}x{} frame) is drawn larger than the footprint allows; shrunk to fit",
            obj.width, obj.height, img.width, img.height
        ));
    }
    let share = (obj.width as f32 * scale / tw as f32).max(obj.height as f32 * scale / th as f32);
    if share < TINY_SHARE {
        flags.push(format!(
            "tiny: the object spans only {:.0}% of the {}x{} footprint ({}x{} of a {}x{} frame); check the generation",
            share * 100.0,
            fp.w,
            fp.h,
            obj.width,
            obj.height,
            img.width,
            img.height
        ));
    }
    if scale > 1.5 {
        flags.push(format!(
            "upscaled ×{scale:.1}: the source frame is only {}x{} px",
            img.width, img.height
        ));
    }
    fixes.push(format!(
        "kept the drawn size: frame scaled to {tw}x{th} (scale {scale:.3}, object {:.0}% of the footprint, Mitchell filter)",
        share * 100.0
    ));
    Fitted {
        img: scale_centred(&obj, scale, tw, th),
        fixes,
        flags,
    }
}

/// Crops a floor tile (bridge decking, dock planks, paving) to its silhouette,
/// turns it a quarter if that matches the footprint better, and stretches it
/// to cover the whole footprint edge to edge, so neighbouring tiles butt
/// together with no gaps.
#[must_use]
pub fn fit_fill(img: &Rgba, fp: Footprint, ppsq: u32) -> Fitted {
    let (tw, th) = (fp.w * ppsq, fp.h * ppsq);
    let mut fixes = Vec::new();
    let mut flags = Vec::new();
    let Some(b) = bbox(img) else {
        return Fitted::nothing_left(tw, th);
    };
    let mut obj = crop(img, b);
    let target = tw as f32 / th as f32;
    obj = turn_to_match(obj, fp, target, 1.0, &mut fixes);
    let m = mismatch(aspect(&obj), target);
    if m > 1.4 {
        flags.push(format!(
            "floor tile aspect {:.2} stretched to the {}x{} footprint ({target:.2}); check",
            aspect(&obj),
            fp.w,
            fp.h
        ));
    }
    let filled = resize(&obj, tw, th, false);
    fixes.push(format!(
        "cropped to the tile ({}x{}) and filled the {tw}x{th} footprint edge to edge",
        obj.width, obj.height
    ));
    Fitted {
        img: filled,
        fixes,
        flags,
    }
}

/// Scales a square-framed piece (wall kits are drawn on a one-square
/// canvas with the vertex or edge midpoint at its centre) to `ppsq`,
/// centre-cropping a non-square canvas first.
#[must_use]
pub fn fit_canvas(img: &Rgba, ppsq: u32) -> Fitted {
    let mut fixes = Vec::new();
    let side = img.width.min(img.height);
    let sq = if img.width == img.height {
        img.clone()
    } else {
        let (x0, y0) = ((img.width - side) / 2, (img.height - side) / 2);
        fixes.push(format!(
            "centre-cropped the {}x{} canvas to {side}x{side}",
            img.width, img.height
        ));
        crop(img, (x0, y0, x0 + side, y0 + side))
    };
    if side != ppsq {
        fixes.push(format!(
            "scaled the canvas {side} → {ppsq} px (Mitchell filter)"
        ));
    }
    Fitted {
        img: resize(&sq, ppsq, ppsq, false),
        fixes,
        flags: Vec::new(),
    }
}

/// Centres `img` on a transparent `w × h` canvas, clipping if larger.
#[must_use]
pub fn place_centred(img: &Rgba, w: u32, h: u32) -> Rgba {
    let mut out = Rgba::new(w, h);
    let ox = (i64::from(w) - i64::from(img.width)) / 2;
    let oy = (i64::from(h) - i64::from(img.height)) / 2;
    for y in 0..img.height {
        for x in 0..img.width {
            let (dx, dy) = (i64::from(x) + ox, i64::from(y) + oy);
            if dx >= 0 && dy >= 0 && dx < i64::from(w) && dy < i64::from(h) {
                out.set(dx as u32, dy as u32, img.get(x, y));
            }
        }
    }
    out
}
