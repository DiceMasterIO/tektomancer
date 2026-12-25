//! River colours of the overview without formed terrain, and the wider trunk
//! of its Classic look.

use super::Feature;
use crate::carto::{river_band_colour, RiverBand};

pub(super) const fn atlas_river_colour(band: RiverBand) -> [u8; 3] {
    match band {
        RiverBand::Light => [91, 153, 171],
        RiverBand::Mid => [60, 135, 162],
        RiverBand::Dark => [32, 98, 132],
    }
}

/// Extends the dark trunks of the Classic look one pixel right and down over
/// land and sea. `features` and `rgb` hold whole rows of `width` pixels; the
/// first `above` rows only lend their trunks to the row below them.
pub(super) fn widen_trunks(width: usize, above: usize, features: &[Feature], rgb: &mut [u8]) {
    let dark = Feature::River(RiverBand::Dark);
    let colour = river_band_colour(RiverBand::Dark);
    for i in above * width..features.len() {
        if matches!(features[i], Feature::Land | Feature::Sea)
            && ((i % width > 0 && features[i - 1] == dark)
                || (i >= width && features[i - width] == dark))
        {
            rgb[i * 3..i * 3 + 3].copy_from_slice(&colour);
        }
    }
}
