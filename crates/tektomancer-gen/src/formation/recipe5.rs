//! Recipe-5 finishing stages, kept exactly as v0.1 ran them so recipe-5
//! worlds regenerate byte for byte (logic/02 §fine-formation recipes):
//! estuarine infill and the old river-mouth deltas, the shore rework, the
//! four-connected drainage guarantees and the glacial trough lakes. No
//! shore layer and no water forms are produced.

use super::lattice::Lattice;
use super::macro_view::MacroView;
use super::{
    coast, glacial, in_discs, sampled, surface, FormationError, SinkTest, LOWSTAND_MM,
    PREPARED_SPACING_UM, TROUGH_SINK_RADIUS_UM,
};

/// Finishes the formed lattice `g` as recipe 5 did.
///
/// # Errors
/// Allocation failure.
pub(super) fn finish(
    mut g: Lattice,
    view: &MacroView<'_>,
    base_seed: u64,
    is_basin: SinkTest<'_>,
) -> Result<Lattice, FormationError> {
    // logic/02 §fine-formation drowned coasts: estuarine infill beyond the
    // relief-dependent ria reach, then deltas at large low river mouths.
    {
        let (macro_fine, relief_q8) = view.on_lattice(&g)?;
        coast::infill(&mut g, &macro_fine, &relief_q8)?;
        drop(macro_fine);
        coast::deltas_v5(&mut g, &relief_q8, base_seed ^ 0xDE17A)?;
    }
    coast::rework_shore(&mut g, -LOWSTAND_MM)?;
    // Final drainage (logic/02 §fine-formation sampled drainage): every fine
    // land cell drains to the sea, and so does the 100 m point-sampled bed,
    // which runs last as the published authority.
    surface::drain(&mut g, is_basin)?;
    sampled::drain_sampled_v5(&mut g, PREPARED_SPACING_UM, is_basin)?;
    // logic/02 §fine-formation glacial lakes: deliberately closed trough
    // basins; the guarantees run again with each trough's sink protected.
    let troughs = glacial::trough_lakes(&mut g)?;
    if !troughs.is_empty() {
        let is_sink = |x_um: i64, y_um: i64| {
            is_basin(x_um, y_um) || in_discs(&troughs, TROUGH_SINK_RADIUS_UM, x_um, y_um)
        };
        surface::drain(&mut g, &is_sink)?;
        sampled::drain_sampled_v5(&mut g, PREPARED_SPACING_UM, &is_sink)?;
    }
    Ok(g)
}
