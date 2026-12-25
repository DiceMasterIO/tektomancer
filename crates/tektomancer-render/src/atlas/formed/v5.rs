//! Formed shading exactly as v0.1 drew recipe-5 worlds (logic/04
//! §atlas-formed recipes). Recipe-6 worlds use the v0.2 palette, surface
//! mottling, sub-grid detail, stored shore classes, snow sky light and the
//! highlight shoulder in [`super::shade`]; recipe-5 worlds keep rendering
//! identically through this module.

use tektomancer_core::biome::Lines;

use super::water::{bytes, ramp};
use super::{
    ambient, ground, heuristic_shore, light, lit_channel, materials, mix, rgb, snow_share,
    sun_share, FormedInputs, Palette, ONE,
};

/// The v0.1 palette.
const PALETTE: Palette = Palette {
    low_wet: 0x66_7338,
    valley: 0x62_7236,
    jitter_fifths: 4,
    crest_thinning: 0,
    canopy: (0x4a_5f2e, 0x5e_7236),
    wet: 0x5a_7038,
    crest_divisor: 4,
};

/// Shaded land colour for one fine point, as recipe-5 worlds render it.
pub(in crate::atlas) fn shade(p: &FormedInputs) -> [u8; 3] {
    let ground = ground(p);
    let slope = ground.slope;
    // v0.1 took the gradient's southward component for the sunny side.
    let sunward = sun_share(p, ground.gy, slope, false);
    let (c, _rock) = materials(p, &PALETTE, Lines::LEGACY, &ground, sunward);
    let c = heuristic_shore(c, p, slope);
    let snow = snow_share(p, Lines::LEGACY, sunward, slope);
    let c = mix(c, rgb(0xde_d8d1), snow);

    let l = light(p, (0, 0));
    let k = (ONE + 2_662 * l / ONE) * ambient(p) / ONE;
    let shadow = [1_229_i64, 983, 1_065];
    let hl = l.max(0) * 492 / ONE;
    bytes(std::array::from_fn(|ch| {
        lit_channel(ch, c[ch], k, l, shadow[ch], hl)
    }))
}

/// Lake water by depth (mm): a lighter shallow margin grading to deep blue
/// (goal 29).
const LAKE_STOPS: [(i64, u32); 5] = [
    (0, 0x6f_b6cc),
    (6_000, 0x3f_8fb8),
    (20_000, 0x27_6fa4),
    (60_000, 0x1a_5289),
    (150_000, 0x12_3d6e),
];

/// Lake colour for one fine point below the saved water surface, as
/// recipe-5 worlds render it.
pub(in crate::atlas) fn lake(depth_mm: i64) -> [u8; 3] {
    bytes(ramp(&LAKE_STOPS, depth_mm))
}
