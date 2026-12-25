//! The opt-in world grade of world-derived tactical images (goal 49,
//! `?world_grade=1`): the compositor pulls ground and water toward the
//! world map's colours ([`tektomancer_tactical::WorldTint`]), read from the relief
//! shader on a world-anchored lattice, so zooming from the relief levels
//! into a tactical map keeps the palette, ground tone and water colour.
//! Without the flag nothing here runs and images are unchanged.

use super::Tactical;
use crate::error::{ServerError, ServerResult};
use std::sync::Arc;
use tektomancer_core::SQUARE_SIZE_UM;
use tektomancer_midzoom::ReliefWorld;
use tektomancer_tactical::compose::world_tint::DEFAULT_STRENGTH_Q12;
use tektomancer_tactical::{TacticalLayout, WorldTint};

/// Squares between world-colour samples (12.5 m): the world map's tone and
/// light at hillside scale, not its 10 m texture.
pub const TINT_STEP_SQ: u32 = 8;

impl Tactical {
    /// Lets world images take the opt-in world grade from `world`'s relief
    /// shading. Without a source, `?world_grade=1` is refused.
    pub fn set_tint_source(&mut self, world: Arc<ReliefWorld>) {
        self.tint_source = Some(world);
    }

    /// The world-colour lattice covering `layout` (which must carry its
    /// world origin), aligned to the global [`TINT_STEP_SQ`] grid so every
    /// render of a pixel interpolates the same points.
    ///
    /// # Errors
    /// No source, no origin, or a relief read failure.
    pub fn world_tint(&self, layout: &TacticalLayout) -> ServerResult<WorldTint> {
        let rw = self.tint_source.as_ref().ok_or_else(|| {
            ServerError::NotFound(
                "this world has no formed fine terrain for the world grade".into(),
            )
        })?;
        let origin = layout.origin.ok_or_else(|| {
            ServerError::BadRequest("the world grade needs a world-anchored layout".into())
        })?;
        let step = i64::from(TINT_STEP_SQ);
        let lo = origin.map(|o| o.div_euclid(step) * step);
        let extent = [i64::from(layout.width), i64::from(layout.height)];
        let points = |a: usize| {
            let hi = origin[a] + extent[a];
            usize::try_from((hi - lo[a]).div_euclid(step) + 2).unwrap_or(2)
        };
        let size = (points(0), points(1));
        // Read `GROW` points more on every side, so a water point's land
        // fill sees the same neighbours whatever the window (review
        // 3.6-10: a cell and its window graded a few bytes apart).
        let padded = (size.0 + 2 * GROW, size.1 + 2 * GROW);
        #[allow(clippy::cast_possible_wrap)] // a few points
        let back = GROW as i64 * step;
        let lattice = tektomancer_midzoom::world_lattice(
            rw,
            (
                (lo[0] - back) * SQUARE_SIZE_UM,
                (lo[1] - back) * SQUARE_SIZE_UM,
            ),
            step * SQUARE_SIZE_UM,
            padded,
        )
        .map_err(|e| ServerError::Internal(format!("world grade: {e}")))?;
        let filled = land_colours(&lattice.colours, &lattice.land, padded);
        // Rivers are lines on the world map; its own blue-teal (the light
        // channel band) stands in for them. Lakes and sea keep their colour.
        let river = [66, 142, 166];
        let water = inner(&lattice.colours, size)
            .zip(inner(&lattice.land, size))
            .map(|(&c, &land)| if land { river } else { c })
            .collect();
        Ok(WorldTint {
            origin: lo,
            step: TINT_STEP_SQ,
            size,
            ground: inner(&filled, size).copied().collect(),
            water,
            strength_q12: DEFAULT_STRENGTH_Q12,
        })
    }
}

/// Lattice steps a water point's land fill grows.
const GROW: usize = 4;

/// The `w × h` points of a row-major lattice inside its border of
/// [`GROW`] points.
fn inner<T>(points: &[T], (w, h): (usize, usize)) -> impl Iterator<Item = &T> {
    points
        .chunks(w + 2 * GROW)
        .skip(GROW)
        .take(h)
        .flat_map(move |row| row.iter().skip(GROW).take(w))
}

/// Ground colours with world water points replaced by the mean of their
/// land neighbours (grown [`GROW`] steps), so a tactical bank the world
/// draws as water is not tinted blue. A point no land reaches keeps a
/// neutral world shore sand (not the lattice's own mean, which depended
/// on the window).
fn land_colours(colours: &[[u8; 3]], land: &[bool], (w, h): (usize, usize)) -> Vec<[u8; 3]> {
    let mut out = colours.to_vec();
    let mut known = land.to_vec();
    for _ in 0..GROW {
        let (prev, prev_known) = (out.clone(), known.clone());
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if prev_known[i] {
                    continue;
                }
                let (mut sum, mut n) = ([0_u32; 3], 0_u32);
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let (nx, ny) = (x.checked_add_signed(dx), y.checked_add_signed(dy));
                    if let (Some(nx), Some(ny)) = (nx, ny) {
                        if nx < w && ny < h && prev_known[ny * w + nx] {
                            for (s, c) in sum.iter_mut().zip(prev[ny * w + nx]) {
                                *s += u32::from(c);
                            }
                            n += 1;
                        }
                    }
                }
                if n > 0 {
                    out[i] = sum.map(|s| u8::try_from(s / n).unwrap_or(255));
                    known[i] = true;
                }
            }
        }
    }
    let fallback = [220, 201, 154];
    for (c, k) in out.iter_mut().zip(&known) {
        if !k {
            *c = fallback;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::land_colours;

    #[test]
    fn water_takes_the_colour_of_its_banks() {
        let (blue, olive, sand) = ([20, 60, 120], [120, 130, 70], [220, 201, 154]);
        let filled = |land| land_colours(&[olive, blue, blue, blue], land, (2, 2));
        assert_eq!(filled(&[true, false, false, false]), [olive; 4]);
        assert_eq!(filled(&[false; 4]), [sand; 4]);
    }
}
