//! The noise fields of the level masks (logic/02 §fine-formation levels and
//! masks): along-range uplift and erodibility variation, the level-0 base
//! perturbation and the band-limited relief of levels 1 and 2.
//!
//! Recipes 5-8 read plain value noise in world metres. Its octaves share
//! the world axes and origin, so 24 km lattice lines are invariant flow
//! lines and gradients lean to the axes: 40.7% of slope-weighted
//! directions within ±10° of an axis against an isotropic 22.2% (review
//! 3.1-4, goal-prompt §7, a source of OI-03's axis lean). Recipe 9 turns
//! every octave to its own angle and origin ([`crate::noise::rotated_noise`]).
//!
//! The passes after the masks turn the domain of their own noise instead, in
//! every recipe (`turned`).
#![allow(clippy::cast_possible_truncation)]

use crate::noise::{fbm, rotated_fbm, rotated_noise, value_noise};

/// A turn of 37° as `(cos, sin)` in Q12.
pub(super) const TURN_37: (i64, i64) = (3_271, 2_465);
/// A turn of 23° the other way as `(cos, sin)` in Q12.
pub(super) const TURN_23_BACK: (i64, i64) = (3_770, -1_600);

/// World metres turned by `(cos, sin)`, so a noise field read there does not
/// print its lattice along the world's axes.
pub(super) fn turned(xm: i64, ym: i64, (cos, sin): (i64, i64)) -> (i32, i32) {
    (
        ((xm * cos - ym * sin) / 4_096) as i32,
        ((xm * sin + ym * cos) / 4_096) as i32,
    )
}

/// One octave at `period` metres, ±32768; recipe 9 turns it to the angle and
/// origin numbered `turn`.
fn octave(seed: u64, xm: i64, ym: i64, period: i32, turn: usize, v9: bool) -> i32 {
    if v9 {
        rotated_noise(seed, xm, ym, period, turn)
    } else {
        value_noise(seed, xm as i32, ym as i32, period)
    }
}

/// Along-range uplift variation, Q16 (about 0.2..1.6 before clamping).
#[must_use]
pub fn uplift_variation(seed: u64, xm: i64, ym: i64, v9: bool) -> i64 {
    let a = i64::from(octave(seed ^ 0x4242, xm, ym, 45_000, 0, v9));
    let b = i64::from(octave(seed ^ 0x4243, xm, ym, 18_000, 1, v9));
    36_045 + (a + b / 2) * 29_491 / 32_768
}

/// Erodibility, 64 = 1, before clamping.
#[must_use]
pub fn erodibility(seed: u64, xm: i64, ym: i64, v9: bool) -> i64 {
    let a = i64::from(octave(seed ^ 0x9191, xm, ym, 14_000, 2, v9));
    let b = i64::from(octave(seed ^ 0x9192, xm, ym, 5_000, 3, v9));
    64 + (a * 32 + b * 16) / 32_768
}

/// Level-0 base perturbation: four octaves from 24 km, ±32768.
#[must_use]
pub fn base(seed: u64, xm: i64, ym: i64, v9: bool) -> i32 {
    if v9 {
        rotated_fbm(seed, xm, ym, 24_000, 4)
    } else {
        fbm(seed, xm as i32, ym as i32, 24_000, 4)
    }
}

/// Band-limited relief of levels 1 and 2 at `period` metres, ±32768.
#[must_use]
pub fn level(seed: u64, xm: i64, ym: i64, period: i32, v9: bool) -> i32 {
    octave(seed, xm, ym, period, 4, v9)
}
