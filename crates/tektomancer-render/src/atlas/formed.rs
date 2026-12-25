//! Recipe-5 land shading (logic/04 §atlas-formed): multi-scale relief light,
//! terrain-driven materials and soft painterly shadows, all integer Q12.
//!
//! Recipe 5 terrain carries real drainage structure at every scale, so the
//! shader lights it at four baselines (39 m, 312 m, 1 km, 3 km). Whole ranges
//! get a lit and a shadowed flank while ridges and gullies stay crisp.
//! Materials come from slope, concavity, aspect and height of the canonical
//! field itself rather than from 100 m saved cells, so colour follows
//! landforms without blocks.
//!
//! [`v5`] draws recipe-5 worlds with the functions of this file it imports,
//! so a change to one of those changes stored recipe-5 worlds too.

mod seafloor;
mod v5;
mod water;

pub(super) use seafloor::{
    relief_weight, sea_soft, shore_water_soft, wants_relief, wants_smoothing,
};
pub(super) use water::{lake, pan, saline_lake, sea, shore_water};

use tektomancer_core::biome::{climate, Lines};

use crate::interpolate::{smooth, ONE};

/// Light from the north-west at 42 degrees: horizontal component per axis
/// (cos 42 / sqrt 2) and vertical component (sin 42), Q12.
const LIGHT_AXIS: i64 = 2_152;
const LIGHT_UP: i64 = 2_741;

/// Heights and slopes sampled around one fine point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FormedInputs {
    /// Height at the point, millimetres.
    pub height_mm: i32,
    /// Absolute position of the point in metres (for seamless texture).
    pub position_m: (i64, i64),
    /// The same position in decimetres, for sub-grid relief at close zoom.
    pub position_dm: (i64, i64),
    /// Physical pixel footprint, micrometres (texture fades before aliasing).
    pub footprint_um: i128,
    /// Gradients (dz/dx, dz/dy) as Q12 slopes at 39 m, 312 m, 1 km and 3 km.
    pub gradients: [(i64, i64); 4],
    /// Mean height of the ring at 156 m minus the point, millimetres
    /// (positive in gullies and valleys, negative on crests).
    pub concavity_mm: i64,
    /// Broad sky exposure, Q12 (4096 = open sky).
    pub sky_q12: i64,
    /// Lowest height on the 156 m ring, millimetres (negative at the shore).
    pub ring_min_mm: i64,
    /// Mean annual temperature at this height, centi-degrees Celsius.
    pub temperature_centi: i32,
    /// Saved moisture, 0..=255.
    pub moisture: u8,
    /// Saved wetness, 0..=255.
    pub wetness: u8,
    /// Stored shore-class weights (Q12) by `ShoreClass` discriminant; all
    /// zero when the world has no shore layer.
    pub shore: [i64; 8],
    /// Recipe-6 look; false renders exactly as v0.1 drew recipe 5
    /// ([`v5::shade`]).
    pub v6: bool,
    /// The tree and snow lines here (`Lines::LEGACY` before recipe 9).
    pub lines: Lines,
    /// Which side the sun shines from, Q12: `ONE` from the south (northern
    /// hemisphere), `-ONE` from the north.
    pub sun_q12: i64,
    /// Recipe 9 and later: sun and shade from the true downhill direction
    /// and the hemisphere. Earlier recipes keep their pinned look, which
    /// took the gradient's southward component for the sunny side.
    pub v9: bool,
}

/// Vertical exaggeration per lighting scale, Q8.
const EXAGGERATION_Q8: [i64; 4] = [256, 384, 768, 1_280];
/// Lighting weights per scale, Q12 (0.30, 0.25, 0.25, 0.20).
const SCALE_WEIGHT_Q12: [i64; 4] = [1_229, 1_024, 1_024, 819];

/// Deterministic bilinear value noise in [0, ONE] on a `period_m` lattice.
fn value_noise(x_m: i64, y_m: i64, period_m: i64) -> i64 {
    let hash = |ix: i64, iy: i64| {
        let mut v = ix.cast_unsigned().wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ iy.cast_unsigned().wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
            ^ 0x0F0E_57C0;
        v ^= v >> 29;
        v = v.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        v ^= v >> 32;
        i64::try_from(v % 4_097).unwrap_or(0)
    };
    let (ix, iy) = (x_m.div_euclid(period_m), y_m.div_euclid(period_m));
    let tx = x_m.rem_euclid(period_m) * ONE / period_m;
    let ty = y_m.rem_euclid(period_m) * ONE / period_m;
    let (sx, sy) = (smooth(0, ONE, tx), smooth(0, ONE, ty));
    let top = hash(ix, iy) + (hash(ix + 1, iy) - hash(ix, iy)) * sx / ONE;
    let bottom = hash(ix, iy + 1) + (hash(ix + 1, iy + 1) - hash(ix, iy + 1)) * sx / ONE;
    top + (bottom - top) * sy / ONE
}

/// Weight (Q12) of the close-zoom smoothing spline: 1 at or below 4 m/px,
/// 0 at or above 12 m/px (logic/04 §atlas-formed close zoom).
pub(super) fn close_zoom_q12(footprint_um: i128) -> i64 {
    ONE - smooth(
        4_000_000,
        12_000_000,
        i64::try_from(footprint_um).unwrap_or(i64::MAX),
    )
}

/// Value noise with its lattice axes broken up: the mean of two copies
/// sampled in domains rotated by 37° and -23° (Q12 cos/sin), so patches do
/// not tile into axis-aligned squares.
fn organic_noise(x_m: i64, y_m: i64, period_m: i64) -> i64 {
    let rot = |c: i64, s: i64| ((x_m * c - y_m * s) / ONE, (x_m * s + y_m * c) / ONE);
    let (ax, ay) = rot(3_271, 2_465); // 37°
    let (bx, by) = rot(3_770, -1_600); // -23°
    (value_noise(ax + 7_919, ay + 3_571, period_m) + value_noise(bx - 1_117, by + 911, period_m))
        / 2
}

fn mix(a: [i64; 3], b: [i64; 3], w: i64) -> [i64; 3] {
    let w = w.clamp(0, ONE);
    std::array::from_fn(|c| a[c] + (b[c] - a[c]) * w / ONE)
}

const fn rgb(hex: u32) -> [i64; 3] {
    [
        ((hex >> 16) & 255) as i64,
        ((hex >> 8) & 255) as i64,
        (hex & 255) as i64,
    ]
}

/// Lambert term minus flat ground for one exaggerated gradient, Q12.
fn relief_term(gx: i64, gy: i64, exaggeration_q8: i64) -> i64 {
    let gx = i128::from(gx * exaggeration_q8 / 256);
    let gy = i128::from(gy * exaggeration_q8 / 256);
    let one = i128::from(ONE);
    let len_sq = gx * gx + gy * gy + one * one;
    let len = i128::try_from(len_sq.unsigned_abs().isqrt()).unwrap_or(i128::MAX);
    let dot = (i128::from(LIGHT_AXIS) * (gx + gy) + i128::from(LIGHT_UP) * one) / len;
    i64::try_from(dot).unwrap_or(0) - LIGHT_UP
}

/// Padé tanh on a Q12 argument, clamped to [-1, 1].
fn soft_q12(x: i64) -> i64 {
    let x = i128::from(x.clamp(-3 * ONE, 3 * ONE));
    let q2 = i128::from(ONE) * i128::from(ONE);
    let v = x * (27 * q2 + x * x) / (27 * q2 + 9 * x * x);
    i64::try_from(v).unwrap_or(0).clamp(-ONE, ONE)
}

/// How much the ground faces the sun, Q12 `-ONE..=ONE`. Before recipe 9
/// the shader took the gradient's southward component, which is the
/// downhill direction's northward share (north-facing read as sunny); the
/// pinned looks keep it. Recipe 9 uses the shared rule: minus the
/// northness times the hemisphere (`tektomancer_core::biome::aspect::sunward`).
fn sun_share(p: &FormedInputs, gy: i64, slope: i64, v9: bool) -> i64 {
    if slope <= 0 {
        return 0;
    }
    let north = gy * ONE / slope;
    if v9 {
        -north * p.sun_q12 / ONE
    } else {
        north
    }
}

/// What differs between the recipe-5 and recipe-6 land materials.
struct Palette {
    /// Lowland vegetation on moist ground.
    low_wet: u32,
    /// Wet valley floors.
    valley: u32,
    /// Share of the fine-scale moisture jitter, in fifths.
    jitter_fifths: i64,
    /// How much convex crests thin the canopy, in twentieths.
    crest_thinning: i64,
    /// Canopy at the two ends of its mottle.
    canopy: (u32, u32),
    /// Wetland tint.
    wet: u32,
    /// Divisor of the ochre crest tint: larger is fainter.
    crest_divisor: i64,
}

/// The recipe-6 palette (v0.2).
const PALETTE: Palette = Palette {
    low_wet: 0x76_7a40,
    valley: 0x6c_7a3c,
    jitter_fifths: 2,
    crest_thinning: 11,
    canopy: (0x52_6030, 0x68_7238),
    wet: 0x62_703c,
    crest_divisor: 3,
};

/// Length of a Q12 gradient.
fn magnitude(x: i64, y: i64) -> i64 {
    let squared = i128::from(x) * i128::from(x) + i128::from(y) * i128::from(y);
    i64::try_from(squared.isqrt()).unwrap_or(0)
}

/// Slope and aspect at one fine point, prefiltered to the output scale.
struct Ground {
    /// Southward component of the material gradient, Q12.
    gy: i64,
    /// Length of the material gradient, Q12.
    slope: i64,
    /// Slope at 312 m, Q12.
    slope_mid: i64,
}

/// Material slope and aspect are prefiltered to the output scale: the
/// 39 m gradient at close range, the 312 m one once a pixel spans a few
/// hundred metres, so gully-scale canopy and rock do not average into
/// speckle (logic/04 §atlas-formed vegetation). Lighting still uses every
/// scale.
fn ground(p: &FormedInputs) -> Ground {
    let broad = smooth(40_000_000, 250_000_000, footprint(p));
    let (fx0, fy0) = p.gradients[0];
    let (mx0, my0) = p.gradients[1];
    let gx = fx0 + (mx0 - fx0) * broad / ONE;
    let gy = fy0 + (my0 - fy0) * broad / ONE;
    Ground {
        gy,
        slope: magnitude(gx, gy),
        slope_mid: magnitude(mx0, my0),
    }
}

/// The pixel footprint in micrometres, saturating.
fn footprint(p: &FormedInputs) -> i64 {
    i64::try_from(p.footprint_um).unwrap_or(i64::MAX)
}

/// Vegetation, wetland and bare rock: the land colour before shore, snow and
/// light, and the rock share (Q12). `sunward` is how far the ground faces
/// the sun.
fn materials(
    p: &FormedInputs,
    palette: &Palette,
    lines: Lines,
    ground: &Ground,
    sunward: i64,
) -> ([i64; 3], i64) {
    let e = i64::from(p.height_mm);
    let slope = ground.slope;
    let mo = i64::from(p.moisture) * ONE / 255;
    let conc = p.concavity_mm;

    // Vegetation by elevation band, moisture-dependent (warm palette).
    let low = mix(rgb(0x8c_8a4c), rgb(palette.low_wet), mo);
    let mid = mix(rgb(0xa8_9058), rgb(0x8a_8446), mo);
    let high = rgb(0x8e_7658);
    let mut c = if e < 600_000 {
        mix(low, mid, smooth(100_000, 600_000, e))
    } else {
        mix(mid, high, smooth(600_000, 1_900_000, e))
    };
    // Green, wet valley floors; drier ochre crests.
    // Steep, rugged ground (steep at 39 m and 312 m) keeps rock colour in
    // its rills: greening every one-cell gully drew a hatch of thin lines
    // across rock faces (logic/04 §atlas-formed materials).
    let rugged = smooth(1_024, 2_458, ground.slope_mid);
    let valley = smooth(5_000, 60_000, conc) / 2 * (ONE - smooth(1_200_000, 2_000_000, e)) / ONE
        * (ONE - rugged)
        / ONE;
    c = mix(c, rgb(palette.valley), valley);
    // Forest canopy (goal 19): needs moisture and warmth; the tree line
    // falls out of temperature at height (≈ +1…+4 °C mean annual); steep
    // faces thin it. Mottled at 200 m and 60 m like tree clusters.
    // Moisture is saved per 100 m cell with 4–13 km soil patches; blend in
    // a fine-scale term so canopy edges are organic, not blobs.
    let (xm, ym) = p.position_m;
    // Texture only where its ~450 m patches span several pixels.
    let fine_keep = ONE - smooth(60_000_000, 200_000_000, footprint(p));
    let fine_mo =
        mo + (organic_noise(xm, ym, 900) - ONE / 2) * palette.jitter_fifths / 5 * fine_keep / ONE;
    // From recipe 6 the canopy follows landform: it thins on convex crests
    // and spurs, so vegetation reads as golden ridges over green hollows
    // rather than random patches (goals 24, 25).
    let crest = smooth(5_000, 50_000, -conc);
    let forest = smooth(90 * ONE / 255, 170 * ONE / 255, fine_mo)
        * lines.growth_q12(i64::from(p.temperature_centi))
        / ONE
        * (ONE - smooth(2_458, 4_096, slope))
        / ONE
        * (ONE - crest * palette.crest_thinning / 20)
        / ONE;
    // Sun-facing slopes are drier: thinner canopy, more ochre; shaded ones
    // keep denser forest (goal 19, aspect).
    let south = sunward.clamp(0, ONE);
    let dry = south * smooth(410, 2_048, slope) / ONE;
    c = mix(c, rgb(0xa0_8a55), dry / 5);
    let forest = forest * (ONE - 2 * dry / 5) / ONE;
    if forest > 0 {
        // Tree-cluster mottle fades to its mean once pixels exceed its
        // wavelength, so overviews do not alias it into speckle.
        let raw = (organic_noise(xm, ym, 200) * 2 + organic_noise(xm + 401, ym - 257, 60)) / 3;
        let keep = ONE - smooth(50_000_000, 200_000_000, footprint(p));
        let mottle = ONE / 2 + (raw - ONE / 2) * keep / ONE;
        let canopy = mix(rgb(palette.canopy.0), rgb(palette.canopy.1), mottle);
        c = mix(c, canopy, forest * (2_253 + 1_843 * mottle / ONE) / ONE);
    }
    c = mix(
        c,
        rgb(palette.wet),
        i64::from(p.wetness) * ONE / 255 / 3 * (ONE - rugged) / ONE,
    );
    c = mix(
        c,
        rgb(0xb0_8e4e),
        smooth(5_000, 60_000, -conc) / palette.crest_divisor,
    );
    // Rock on steep faces, more at altitude.
    // Rock needs steepness at both 39 m and 312 m: small incised lowland
    // gullies stay vegetated; real mountain faces and cliffs show rock.
    let rock = smooth(1_843, 3_686, slope) * smooth(1_024, 2_048, ground.slope_mid) / ONE
        * (1_024 + 3_072 * smooth(300_000, 1_500_000, e) / ONE)
        / ONE;
    (mix(c, rgb(0x74_6e68), rock), rock)
}

/// Shore without a stored layer: sand on low, gentle ground touching the
/// sea; bare rock where steep ground meets it (goals 16, 31).
fn heuristic_shore(mut c: [i64; 3], p: &FormedInputs, slope: i64) -> [i64; 3] {
    let e = i64::from(p.height_mm);
    if p.ring_min_mm < 0 {
        let low = ONE - smooth(1_500, 6_000, e);
        let gentle = ONE - smooth(410, 1_229, slope);
        c = mix(c, rgb(0xdc_c99a), low * gentle / ONE);
        c = mix(
            c,
            rgb(0x94_8a7c),
            smooth(1_229, 2_458, slope) * (ONE - smooth(20_000, 80_000, e)) / ONE,
        );
    }
    c
}

/// Snow and ice share (Q12) from mean annual temperature at this height
/// (goal 20): perennial snow ramps in from -4 C to -7 C (the Alpine ELA sits
/// near -5 C mean annual). Sun-facing slopes count 1.5 C warmer and gullies
/// up to 2.5 C colder, so snow streaks down couloirs; convex ridges are
/// wind-scoured (up to 1.5 C warmer); cliffs shed snow.
fn snow_share(p: &FormedInputs, lines: Lines, sunward: i64, slope: i64) -> i64 {
    let conc = p.concavity_mm;
    let t_eff = i64::from(p.temperature_centi) + i64::from(climate::SNOW_SUN_CENTI) * sunward / ONE
        - i64::from(climate::SNOW_HOLLOW_CENTI) * smooth(0, 40_000, conc) / ONE
        + i64::from(climate::SNOW_RIDGE_CENTI) * smooth(0, 40_000, -conc) / ONE;
    lines.snow_q12(t_eff, slope)
}

/// Multi-scale light, Q12, with `runnels` added to the finest gradient.
fn light(p: &FormedInputs, runnels: (i64, i64)) -> i64 {
    let mut lit = 0;
    for k in 0..4 {
        let (gx, gy) = p.gradients[k];
        let (gx, gy) = if k == 0 {
            (gx + runnels.0, gy + runnels.1)
        } else {
            (gx, gy)
        };
        lit += SCALE_WEIGHT_Q12[k] * relief_term(gx, gy, EXAGGERATION_Q8[k]) / ONE;
    }
    soft_q12(lit * 12 / 5)
}

/// Ambient occlusion from concavity and sky exposure, Q12.
fn ambient(p: &FormedInputs) -> i64 {
    (ONE - 901 * smooth(0, 120_000, p.concavity_mm) / ONE) * (ONE * 3 + p.sky_q12) / (4 * ONE)
}

/// Highlight tint of sunlit ground, Q12 per channel.
const HIGHLIGHT_TINT: [i64; 3] = [ONE, 3_891, 3_277];

/// One channel of the lit pixel: `c` under brightness `k`, mixed toward
/// `shadow` where light `l` is negative, with the highlight `hl` added.
fn lit_channel(ch: usize, c: i64, k: i64, l: i64, shadow: i64, hl: i64) -> i64 {
    let sw = (-l).max(0) * 1_843 / ONE;
    let base = c * k / ONE;
    let tinted = base * (ONE - sw) / ONE + shadow * sw / ONE * c.max(77) / ONE;
    tinted + (hl * HIGHLIGHT_TINT[ch] / ONE) * 255 / ONE + if ch == 2 { 8 * sw / ONE } else { 0 }
}

/// Shaded land colour for one fine point.
pub(super) fn shade(p: &FormedInputs) -> [u8; 3] {
    if !p.v6 {
        return v5::shade(p);
    }
    let e = i64::from(p.height_mm);
    let ground = ground(p);
    let slope = ground.slope;
    // The gradient's y runs south, so `gy / slope` is the downhill
    // direction's northward share; recipe 9 turns it to the sun's side of
    // either hemisphere.
    let sunward = sun_share(p, ground.gy, slope, p.v9);
    let (mut c, rock) = materials(p, &PALETTE, p.lines, &ground, sunward);
    // Surface mottling (logic/04 §atlas-formed materials): rock, scree and
    // turf vary in tone at 250 m and 90 m, ±9% on rock and ±5% on turf.
    // It fades out before its wavelength drops below a few pixels.
    {
        let keep = ONE - smooth(40_000_000, 120_000_000, footprint(p));
        if keep > 0 {
            let (mx, my) = p.position_m;
            let n = (organic_noise(mx + 311, my - 97, 250) * 2
                + organic_noise(mx - 57, my + 211, 90))
                / 3
                - ONE / 2;
            let amp = 205 + 164 * rock / ONE; // 5% .. 9% of ONE
            let f = ONE + n * 2 * amp / ONE * keep / ONE;
            c = std::array::from_fn(|ch| c[ch] * f / ONE);
        }
        // Finer 40 m and 20 m tone once pixels resolve it (goal 33).
        let t = super::detail::tone(p.position_dm, p.footprint_um);
        let f = ONE + t * (164 + 123 * rock / ONE) / ONE;
        c = std::array::from_fn(|ch| c[ch] * f / ONE);
    }
    // Shore (goals 16, 31). With a stored shore layer each class paints its
    // own material near the waterline; without one, the heuristic applies.
    let stored: i64 = p.shore[1..].iter().sum();
    c = if stored > 0 {
        shore_land(c, &p.shore, e, slope)
    } else {
        heuristic_shore(c, p, slope)
    };
    let snow = snow_share(p, p.lines, sunward, slope);
    c = mix(c, rgb(0xde_d8d1), snow);

    // Multi-scale light, plus sub-grid runnels once pixels are small enough
    // to draw them (logic/04 §atlas-formed detail).
    let strength = 614 + 2_458 * smooth(410, 2_867, slope) / ONE + 4_915 * rock / ONE;
    let (bx, by, trough) =
        super::detail::relief(p.position_dm, p.footprint_um, p.gradients[1], strength);
    let l = light(p, (bx, by));
    let ao = ambient(p) * (ONE - trough.clamp(0, ONE) / 4) / ONE;
    let k = (ONE + 2_867 * l / ONE) * ao / ONE;
    // Snow and ice take sky light: their range is pulled toward flat light,
    // so lit snow keeps gradation and shaded snow reads blue-grey rather
    // than charcoal (goals 20, 24).
    let k = k + (ONE - k) * snow * 2 / 5 / ONE;
    let shadow: [i64; 3] = std::array::from_fn(|ch| {
        [1_229, 983, 1_065][ch] + ([1_720, 1_880, 2_380][ch] - [1_229, 983, 1_065][ch]) * snow / ONE
    });
    let hl = l.max(0) * 492 / ONE * (ONE - snow / 2) / ONE;
    water::bytes(std::array::from_fn(|ch| {
        shoulder(lit_channel(ch, c[ch], k, l, shadow[ch], hl))
    }))
}

/// Soft highlight shoulder: values above 190 approach 255 asymptotically,
/// so bright snow, sand and sunlit crests keep gradation instead of
/// clipping to flat white.
fn shoulder(v: i64) -> i64 {
    if v <= 190 {
        v
    } else {
        190 + 65 * (v - 190) / (v - 190 + 65)
    }
}

/// Share of a stored shore class on water from its bilinear Q12 weight `w`:
/// the weight itself, boosted by half so a flat or estuary cell reads at
/// full strength at its centre and feathers across the next 100 m.
fn shore_share(w: i64) -> i64 {
    (w * 3 / 2).min(ONE)
}

/// Stored shore classes on land (logic/04 §atlas-formed shore): `w` are
/// Q12 weights by class, `e` the height (mm) and `slope` the local slope
/// (Q12). Beaches are bright sand or grey shingle on the low strip above
/// the water; cliffs show bare rock on their steep faces; rocky shores a
/// darker rock band; salt marsh a muted olive.
fn shore_land(mut c: [i64; 3], w: &[i64; 8], e: i64, slope: i64) -> [i64; 3] {
    // Class shares among the classified neighbours: the 100 m class grid
    // picks the material, the fine height and slope place it, so the
    // painted band follows the smooth waterline contour.
    let total: i64 = w[1..].iter().sum::<i64>().max(1);
    let low = ONE - smooth(2_000, 7_000, e);
    let band = ONE - smooth(2_000, 12_000, e);
    let steep = smooth(1_229, 2_867, slope);
    let layers: [(usize, u32, i64); 5] = [
        (1, 0xe2_d0a0, low),                           // sand beach
        (2, 0xb4_ab98, low),                           // shingle beach
        (3, 0x8e_8476, steep.max(band / 2)),           // cliff face
        (4, 0x86_8073, band * 2 / 3),                  // rocky shore
        (5, 0x86_8f5c, ONE - smooth(1_500, 5_000, e)), // salt marsh
    ];
    for (class, colour, reach) in layers {
        let k = w[class] * ONE / total * reach / ONE;
        if k > 0 {
            c = mix(c, rgb(colour), k);
        }
    }
    c
}
