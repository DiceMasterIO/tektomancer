//! The multi-resolution level loop of fine formation (logic/02
//! §fine-formation levels, masks, rock strength, maturity, roughness and
//! seams), shared by recipes 5 and 6. Recipe 6 adds the maturity and
//! relief-scaling fields, pre-erosion roughness, a lower channel-initiation
//! area and a single seam pass; recipe 5 runs exactly as v0.1 did.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]

use rayon::prelude::*;

use super::drainage::FIXED;
use super::incision::{self, LevelFields, LevelParams, Scratch, ShapeFields};
use super::lattice::{alloc, at_nodes, Lattice};
use super::level_noise::{self, turned, TURN_23_BACK};
use super::macro_view::{relief_mask_q8, MacroView};
use super::{
    arid, coastal, floodplain, surface, FormationError, FormationPlan, Recipe, SinkTest,
    BASE_NOISE_MM, CHANNEL_AREA_Q8, CHANNEL_AREA_Q8_V5, COARSE_KAPPA_Q16, FINE_SPACING_UM,
    HILL_KAPPA_Q16, ITERATIONS, K_Q16, LAMBDA_Q16, LEVELS, LEVEL_NOISE_Q16, LOWLAND_CREEP_Q16,
    LOWLAND_RELIEF_M, LOWSTAND_MM, RELIEF_FULL_M, STOCHASTIC_Q16, TALUS_Q16, UPLIFT_FRACTION_Q16,
};
use crate::noise::value_noise;

/// Runs every level, coarse to fine, and returns the finest lattice.
/// `is_basin` marks the fixed endorheic sink discs.
///
/// # Errors
/// Allocation failure.
pub(super) fn run(
    plan: &FormationPlan,
    view: &MacroView<'_>,
    base_seed: u64,
    is_basin: SinkTest<'_>,
) -> Result<Lattice, FormationError> {
    let mut prev: Option<Lattice> = None;
    for (k, &(w, h)) in plan.dims.iter().enumerate() {
        let d = FINE_SPACING_UM << (LEVELS - 1 - k);
        let finest = k + 1 == LEVELS;
        let seed = base_seed.wrapping_add((k as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut scratch = Scratch::new(w * h)?;
        let masks = Masks::new(view, base_seed, (w, h, d))?;
        // Level surface: the macro surface, then the warped parent.
        let mut g = match prev.take() {
            None => Lattice {
                width: w,
                height: h,
                spacing_um: d,
                z: at_nodes(w, h, d, |x, y| view.height(x, y))?,
            },
            Some(p) => {
                let (warp_um, wavelength_um) = (p.spacing_um * 3 / 5, p.spacing_um * 5);
                p.resample_warped(w, h, d, warp_um, wavelength_um, seed ^ 0x3A2F)?
            }
        };
        if let (true, Some((_, relief))) = (finest, &masks.shape) {
            // logic/02 §fine-formation roughness: added before the finest
            // erosion pass (and into its envelope target) so channels cut
            // through it and drainage adapts, instead of fills flattening
            // post-hoc hollows into streaks. No channels exist yet, so the
            // channel mask is inactive here (no area: a zero vector of
            // u64 per finest cell, 2.6 GB at full size, was the peak's
            // largest single allocation).
            let open: Vec<u8> = alloc(w * h)?;
            surface::roughen(&mut g, &open, None, relief, base_seed ^ 0x2006)?;
        }
        // The envelope target: macro at level 0, the inherited parent after,
        // and the fixed cells at the height they are fixed at.
        scratch.raw_target().copy_from_slice(&g.z);
        let flags = fix_and_perturb(&mut g, view, k, (base_seed, seed), is_basin)?;
        for ((raw, &z), &f) in scratch.raw_target().iter_mut().zip(&g.z).zip(&flags) {
            if f & FIXED != 0 {
                *raw = z;
            }
        }
        let params = level_params(view, k, d, seed);
        incision::prepare_target(w, h, params.blur_cells, &mut scratch);
        incision::run(&mut g, &masks.fields(&flags), &params, &mut scratch)?;
        if k >= 2 {
            let mut chan = std::mem::take(&mut scratch.tmp);
            floodplain::apply(&mut g, &flags, &masks.lowland, &scratch, &mut chan);
        }
        if finest {
            // logic/02 §fine-formation seams: the D8 talus cap leaves
            // one-cell diagonal seams (metres deep) across every hillslope.
            // Binomial passes remove them (two for recipe 5, one for recipe 6,
            // whose pre-erosion roughness needs no second pass); features
            // wider than a few cells, including crests and valleys, keep
            // their shape.
            surface::smooth_seams(&mut g, &flags, if view.v6 { 1 } else { 2 })?;
        }
        prev = Some(g);
    }
    prev.ok_or(FormationError::ArithmeticOverflow)
}

/// Position of node `i` of a `w`-wide lattice at spacing `d`, in whole metres
/// and as that point in micrometres: masks and noise read the world there.
fn node(i: usize, w: usize, d: i64) -> ((i64, i64), (i64, i64)) {
    let metres = |k: usize| k as i64 * d / 1_000_000;
    let (xm, ym) = (metres(i % w), metres(i / w));
    ((xm, ym), (xm * 1_000_000, ym * 1_000_000))
}

/// The per-node fields of one level, all fixed in world coordinates.
struct Masks {
    uplift: Vec<u8>,
    erodibility: Vec<u8>,
    lowland: Vec<u8>,
    rock: Vec<u8>,
    /// Maturity and relief scaling (recipe 6 on).
    shape: Option<(Vec<u8>, Vec<u8>)>,
    /// Runoff weights (recipe 7 on).
    runoff: Option<Vec<u16>>,
}

impl Masks {
    fn new(
        view: &MacroView<'_>,
        base_seed: u64,
        (w, h, d): (usize, usize, i64),
    ) -> Result<Self, FormationError> {
        let n = w * h;
        let v9 = view.recipe >= Recipe::V9;
        // Masks from macro relief (logic/02 §fine-formation masks).
        let mut uplift: Vec<u8> = alloc(n)?;
        let mut erodibility: Vec<u8> = alloc(n)?;
        let mut lowland: Vec<u8> = alloc(n)?;
        uplift
            .par_iter_mut()
            .zip(erodibility.par_iter_mut())
            .zip(lowland.par_iter_mut())
            .enumerate()
            .for_each(|(i, ((u, e), l))| {
                let ((xm, ym), (x, y)) = node(i, w, d);
                let rel = view.belt_m(x, y);
                // Along-range variation of uplift (0.2..1.6) and erodibility;
                // recipe 9 rotates every octave (review 3.1-4).
                let md = level_noise::uplift_variation(base_seed, xm, ym, v9);
                // Low relative uplift on flat macro terrain (2% floor, ramping
                // smoothly with relief): plains keep gentle drainage relief
                // without being built up into talus-steep gullies.
                let mask = 1_311 + 64_225 * rel.min(RELIEF_FULL_M) / RELIEF_FULL_M;
                let um = (mask * md.clamp(13_107, 104_858) / 65_536) * 128 / 65_536;
                *u = um.clamp(0, 255) as u8;
                let ev = level_noise::erodibility(base_seed, xm, ym, v9);
                *e = ev.clamp(16, 160) as u8;
                *l = (256 - 256 * rel.min(LOWLAND_RELIEF_M) / LOWLAND_RELIEF_M).clamp(0, 255) as u8;
            });
        let shape = if view.v6 {
            // logic/02 §fine-formation maturity: slowly varying (8-25 km,
            // rotated) landscape maturity; mature patches keep rounded crests
            // and rolling uplands, young ones are fully dissected.
            let soft = at_nodes(w, h, d, |x, y| {
                let (rx, ry) = turned(x / 1_000_000, y / 1_000_000, TURN_23_BACK);
                let v = i64::from(value_noise(base_seed ^ 0x50F7, rx, ry, 25_000)) * 2
                    + i64::from(value_noise(base_seed ^ 0x50F8, rx, ry, 8_000));
                // v in about ±1.5 * 32768; map to 0..255 with a soft centre.
                (128 + v * 200 / (3 * 32_768)).clamp(0, 255) as u8
            })?;
            let mut relief: Vec<u8> = alloc(n)?;
            relief.par_iter_mut().enumerate().for_each(|(i, o)| {
                let (_, (x, y)) = node(i, w, d);
                *o = relief_mask_q8(view.belt_m(x, y));
            });
            Some((soft, relief))
        } else {
            None
        };
        // logic/02 §fine-formation climate runoff (recipe 7): contributing
        // area counts runoff, so arid ground forms fewer, smaller channels.
        let runoff = match view.water {
            Some(_) => Some(arid::weights(view, w, h, d)?),
            None => None,
        };
        // logic/02 §fine-formation rock strength: talus slope varies ±30%
        // with lithology-like noise fixed in world coordinates, so strong
        // rock stands as steeper ribs and faces instead of uniform planes.
        // Rotated 37° so lattice cells do not imprint axis-aligned
        // lithology; three octaves down to 150 m vary gully initiation
        // and facet steepness locally (breaks parallel combs). The shore
        // pass reads the same field as its rock proxy.
        let rock = at_nodes(w, h, d, |x, y| {
            coastal::rock_strength_q8(base_seed, x / 1_000_000, y / 1_000_000)
        })?;
        Ok(Self {
            uplift,
            erodibility,
            lowland,
            rock,
            shape,
            runoff,
        })
    }

    fn fields<'a>(&'a self, flags: &'a [u8]) -> LevelFields<'a> {
        LevelFields {
            flags,
            uplift: &self.uplift,
            erodibility: &self.erodibility,
            runoff: self.runoff.as_deref(),
            creep: &self.lowland,
            rock: &self.rock,
            shape: self
                .shape
                .as_ref()
                .map(|(soft, relief)| ShapeFields { soft, relief }),
        }
    }
}

/// Fixes the base level of level `k` on its surface and adds the level's
/// band-limited relief to every other node. Returns the `FIXED` flags.
fn fix_and_perturb(
    g: &mut Lattice,
    view: &MacroView<'_>,
    k: usize,
    (base_seed, level_seed): (u64, u64),
    is_basin: SinkTest<'_>,
) -> Result<Vec<u8>, FormationError> {
    let (w, h, d) = (g.width, g.height, g.spacing_um);
    let v9 = view.recipe >= Recipe::V9;
    let level_amp = relief_step_mm(LEVEL_NOISE_Q16, k, d);
    let mut flags: Vec<u8> = alloc(w * h)?;
    g.z.par_iter_mut()
        .zip(flags.par_iter_mut())
        .enumerate()
        .for_each(|(i, (z, f))| {
            let (x, y) = (i % w, i / w);
            let ((xm, ym), (x_um, y_um)) = node(i, w, d);
            let target = view.height(x_um, y_um);
            let rim = x == 0 || y == 0 || x == w - 1 || y == h - 1;
            if (target <= -LOWSTAND_MM && view.is_ocean(x_um, y_um)) || rim {
                // Open ocean below the lowstand, and the domain rim, are
                // fixed base level; the rim is always sea. A closed
                // depression deeper than the lowstand forms as land
                // (logic/02 §fine-formation basins).
                *f = FIXED;
                *z = target.min(-LOWSTAND_MM);
                return;
            }
            if is_basin(x_um, y_um) {
                // Tectonic basin floor: fixed at the macro surface, a
                // base level for rivers; hydrology decides its lake.
                *f = FIXED;
                *z = target;
                return;
            }
            let relief_share = || view.belt_m(x_um, y_um).min(RELIEF_FULL_M);
            let dz = match k {
                0 => {
                    let mask = 9_830 + 55_706 * relief_share() / RELIEF_FULL_M;
                    BASE_NOISE_MM * mask / 65_536
                        * i64::from(level_noise::base(base_seed ^ 77, xm, ym, v9))
                        / 32_768
                }
                1 | 2 => {
                    let mask = 6_554 + 58_982 * relief_share() / RELIEF_FULL_M;
                    let period = ((d * 27 / 10) / 1_000_000).max(2) as i32;
                    level_amp * mask / 65_536
                        * i64::from(level_noise::level(level_seed, xm, ym, period, v9))
                        / 32_768
                }
                _ => 0,
            };
            *z = i32::try_from(i64::from(*z) + dz).unwrap_or(*z);
        });
    Ok(flags)
}

/// `share_q16` of the height a talus slope of level `k` gains over one node,
/// millimetres.
fn relief_step_mm(share_q16: i64, k: usize, d: i64) -> i64 {
    share_q16 * TALUS_Q16[k] / 65_536 * d / 1000 / 65_536
}

/// The coefficients of level `k` at spacing `d`. The three coarse levels
/// diffuse to set a valley spacing; from level 3 on hillslopes creep below a
/// channel-initiation area instead.
fn level_params(view: &MacroView<'_>, k: usize, d: i64, seed: u64) -> LevelParams {
    let fine = k >= 3;
    let channel_area_q8 = if view.v6 {
        CHANNEL_AREA_Q8
    } else {
        CHANNEL_AREA_Q8_V5
    };
    LevelParams {
        k_q16: K_Q16,
        talus_q16: TALUS_Q16[k],
        lambda_q16: LAMBDA_Q16[usize::from(k > 0)],
        blur_cells: if k == 0 { 8 } else { 4 },
        iterations: ITERATIONS[k],
        kappa_q16: if fine { 0 } else { COARSE_KAPPA_Q16 },
        stoch_q16: STOCHASTIC_Q16,
        seed,
        uplift_mm: relief_step_mm(UPLIFT_FRACTION_Q16, k, d),
        eps_mm: i32::try_from((d / 19_531_250).max(1)).unwrap_or(1),
        area_unit: 1 << (2 * (LEVELS - 1 - k)),
        floor_mm: incision::LAND_FLOOR_MM - LOWSTAND_MM,
        creep_kappa_q16: LOWLAND_CREEP_Q16,
        hill_kappa_q16: if fine { HILL_KAPPA_Q16 } else { 0 },
        channel_area_q8: if fine { channel_area_q8 } else { 0 },
        convergent_area: fine,
        v9: view.recipe >= Recipe::V9,
    }
}
