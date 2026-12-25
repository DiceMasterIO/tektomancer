//! Effect art (`effect.<name>`): transparent textures and decals that a
//! consumer draws over tiles. Unlike every other class they keep their
//! alpha: no background matte, no shadow strip, no opaque flattening. A
//! texture is made to wrap with an alpha-aware offset blend; a decal is
//! faded to nothing before its border; light-on-black sources get their
//! alpha from brightness (`alpha = "luminance"`).

// Pixel indices are bounded by image dimensions (u32), so casts are exact.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]

use crate::cleanup::crop_to_aspect;
use crate::image_io::RawImage;
use crate::manifest::AlphaMode;
use crate::ops::{premultiply, resize, to_u8, unpremultiply};
use tektomancer_tactical::catalog::Footprint;
use tektomancer_tactical::noise::smoothstep;
use tektomancer_tactical::validate::seam_ratio_alpha;
use tektomancer_tactical::Rgba;

/// A prepared effect.
#[derive(Debug, Clone)]
pub struct Effect {
    /// `footprint × ppsq`, straight alpha.
    pub img: Rgba,
    /// What was done.
    pub fixes: Vec<String>,
    /// What needs a look.
    pub flags: Vec<String>,
}

/// Brightness at or below which a luminance source is fully transparent.
const FLOOR: u8 = 6;
/// Mean border brightness under which an opaque file counts as light on black.
const DARK_BORDER: f32 = 30.0;
/// Allowed seam ratio; the validator's limit.
const SEAM_LIMIT: f32 = 2.0;

/// Prepares one raw effect image. `mode` is the manifest's `alpha` key.
#[must_use]
pub fn prepare(
    raw: &RawImage,
    fp: Footprint,
    ppsq: u32,
    tileable: bool,
    mode: Option<AlphaMode>,
) -> Effect {
    let mut fixes = Vec::new();
    let mut flags = Vec::new();
    let luminance = match mode {
        Some(AlphaMode::Luminance) => true,
        Some(AlphaMode::Source) => false,
        None => !raw.has_alpha && dark_border(&raw.rgba),
    };
    let mut img = if luminance {
        let how = if mode.is_some() {
            "alpha = luminance"
        } else {
            "opaque file with a black border"
        };
        fixes.push(format!("alpha from brightness ({how}); light on black"));
        from_luminance(&raw.rgba)
    } else {
        if raw.has_alpha {
            fixes.push("kept the source alpha".into());
        } else {
            flags.push(
                "no transparency: ask for a transparent PNG, or light on black with `alpha = \"luminance\"`"
                    .into(),
            );
        }
        raw.rgba.clone()
    };
    let (tw, th) = (fp.w * ppsq, fp.h * ppsq);
    img = crop_to_aspect(img, tw, th, &mut fixes);
    if (img.width, img.height) != (tw, th) {
        fixes.push(format!(
            "resized {}x{} → {tw}x{th} (Mitchell filter, premultiplied alpha)",
            img.width, img.height
        ));
        img = resize(&img, tw, th, tileable);
    }
    if tileable {
        let before = seam_ratio_alpha(&img);
        offset_blend(&mut img);
        let after = seam_ratio_alpha(&img);
        fixes.push(format!(
            "seam fixed by alpha-aware offset-and-blend (seam ratio {before:.2} → {after:.2})"
        ));
        if after > SEAM_LIMIT {
            flags.push(format!("seam ratio {after:.2} still above {SEAM_LIMIT:.1}"));
        }
    } else {
        fade_border(&mut img);
        fixes.push("faded the border to transparent so the decal never clips".into());
    }
    let n = img.data.len() / 4;
    let clear = img.pixels().iter().filter(|p| p[3] == 0).count();
    if clear == n {
        flags.push("the effect is fully transparent".into());
    } else if clear == 0 && !img.pixels().iter().any(|p| p[3] < 255) {
        flags.push("the effect is fully opaque".into());
    }
    Effect { img, fixes, flags }
}

/// Whether the outer 2% of an opaque image is near black.
fn dark_border(img: &Rgba) -> bool {
    let (w, h) = (img.width, img.height);
    let band = (w.min(h) / 50).max(1);
    let (mut sum, mut n) = (0u64, 0u64);
    for y in 0..h {
        for x in 0..w {
            if x < band || y < band || x >= w - band || y >= h - band {
                let p = img.get(x, y);
                sum += u64::from(p[0].max(p[1]).max(p[2]));
                n += 1;
            }
        }
    }
    n > 0 && (sum as f32 / n as f32) < DARK_BORDER
}

/// Alpha is the brightest channel; colour is the straight (un-premultiplied)
/// colour that, drawn over black, gives the source back.
fn from_luminance(src: &Rgba) -> Rgba {
    let mut out = src.clone();
    for p in out.pixels_mut() {
        let a = p[0].max(p[1]).max(p[2]);
        *p = if a <= FLOOR {
            [0, 0, 0, 0]
        } else {
            let k = 255.0 / f32::from(a);
            [
                to_u8(f32::from(p[0]) * k),
                to_u8(f32::from(p[1]) * k),
                to_u8(f32::from(p[2]) * k),
                a,
            ]
        };
    }
    out
}

/// Blends the image with a copy rolled by half a tile, in premultiplied
/// alpha, so the wrap is continuous in colour and in opacity.
pub fn offset_blend(img: &mut Rgba) {
    let (w, h) = (img.width, img.height);
    let band = (w.min(h) / 4).max(1) as f32;
    let src = img.clone();
    for y in 0..h {
        for x in 0..w {
            let wo = smoothstep(x.min(w - 1 - x) as f32 / band)
                * smoothstep(y.min(h - 1 - y) as f32 / band);
            let a = premultiply(src.get(x, y));
            let b = premultiply(src.get((x + w / 2) % w, (y + h / 2) % h));
            let m: [f32; 4] = std::array::from_fn(|c| wo * a[c] + (1.0 - wo) * b[c]);
            img.set(x, y, unpremultiply(m));
        }
    }
}

/// Multiplies alpha by a smooth ramp over the outer 8% of each side.
fn fade_border(img: &mut Rgba) {
    let (w, h) = (img.width, img.height);
    let band = (w.min(h) as f32 * 0.08).max(1.0);
    for y in 0..h {
        for x in 0..w {
            let d = (x.min(w - 1 - x).min(y).min(h - 1 - y)) as f32;
            let k = smoothstep(d / band);
            let mut p = img.get(x, y);
            p[3] = to_u8(f32::from(p[3]) * k);
            if p[3] == 0 {
                p = [0; 4];
            }
            img.set(x, y, p);
        }
    }
}
