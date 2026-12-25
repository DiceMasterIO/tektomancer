//! Isostatic base elevation and the coastline cut (`logic/01` step 3).

use super::box_blur;

/// Base elevation of continental crust before tectonics, millimetres.
pub const CONTINENTAL_BASE_MM: i32 = 320_000;
/// Base elevation of oceanic crust before tectonics, millimetres.
pub const OCEANIC_BASE_MM: i32 = -2_100_000;

/// Continentality scale: 0 is fully oceanic crust, 1000 fully continental.
pub const CONTINENTALITY_FULL: i32 = 1000;

/// Box-blur passes applied to the binary crust field.
///
/// A real continental margin is a shelf and a slope spanning tens of
/// kilometres. Assigning crust per cell gives a 2,420 mm-per-4-km cliff at
/// every plate boundary, and because the sea-level contour then falls inside
/// one bilinear patch the coastline comes out as rectangular steps. Blurring
/// the crust indicator first turns that cliff into a shelf.
pub const SHELF_PASSES: u32 = 6;
/// Half-width of each blur pass, in 4 km cells.
pub const SHELF_RADIUS: i32 = 2;

/// Radial mask placing the landmass in the middle of the domain.
///
/// `logic/01` step 1 seeds plates on a domain about twice the visible
/// continent and forces the rim oceanic, which only implies a centred
/// continent when the domain is large enough for the plate mixture to work
/// out. On a small domain it does not: the micro continent came out 18 per
/// mille land. This makes the intent explicit at every scale — full
/// continental weight across the middle, falling to open ocean at the rim.
#[must_use]
pub fn continental_mask(x: i32, y: i32, w: i32, h: i32) -> i32 {
    // logic/01 "Radial coast correction": use Euclidean distance in the
    // normalized domain. A max-axis distance makes square contours whose
    // straight flanks propagate into physical terrain and drainage.
    // The widest i32 inputs produce normalized magnitudes below 2^43, so
    // both squares and their sum are representable in u128.
    let nx = (i128::from(x) * 2 - i128::from(w)).unsigned_abs() * 1024
        / u128::try_from(w.max(1)).unwrap_or(1);
    let ny = (i128::from(y) * 2 - i128::from(h)).unsigned_abs() * 1024
        / u128::try_from(h.max(1)).unwrap_or(1);
    let r = (nx * nx + ny * ny).isqrt();
    const CORE: u128 = 80; // full weight inside this radius
    const EDGE: u128 = 400; // open ocean beyond this
    if r <= CORE {
        return CONTINENTALITY_FULL;
    }
    if r >= EDGE {
        return 0;
    }
    let t = 1024 - (r - CORE) * 1024 / (EDGE - CORE);
    let t2 = t * t / 1024;
    let t3 = t2 * t / 1024;
    i32::try_from((3 * t2 - 2 * t3) * u128::from(CONTINENTALITY_FULL.unsigned_abs()) / 1024)
        .unwrap_or(0)
}

/// Smooths a binary crust field into a continentality gradient in
/// `0..=CONTINENTALITY_FULL`.
///
/// Separable box blur, integer throughout.
#[must_use]
pub fn shelf_gradient(binary: &[i32], w: i32, h: i32) -> Vec<i32> {
    let mut cur: Vec<i64> = binary.iter().copied().map(i64::from).collect();
    box_blur(&mut cur, w, h, SHELF_RADIUS, SHELF_PASSES);

    // Blurring pulls the field toward its mean, and on a domain only a few
    // blur-widths across that mean sits near the middle of the crust range —
    // which is below sea level, so the whole continent drowns. The micro
    // continent came out 18 per mille land before this. Stretching the result
    // back to the full range keeps the shelf gradient while preserving how
    // much crust is continental.
    let full = i64::from(CONTINENTALITY_FULL);
    let lo = cur.iter().copied().min().unwrap_or(0);
    let hi = cur.iter().copied().max().unwrap_or(full);
    let span = (hi - lo).max(1);
    cur.into_iter()
        .map(|v| i32::try_from((v - lo) * full / span).unwrap_or(0))
        .collect()
}

/// Continentality at which the base surface crosses sea level.
///
/// A straight line from the oceanic base to the continental one puts this
/// crossing at 0.87, so a cell needed 87% continental crust merely to be dry
/// — which drowned the micro continent to 18 per mille land. Real margins
/// are not linear either: the abyssal plain, the slope, and the shelf occupy
/// very different elevation spans for similar widths of crust.
pub const SEA_LEVEL_AT: i32 = 500;

/// Elevation of freshly continental crust at the shoreline, millimetres.
const COAST_BASE_MM: i32 = 90_000;

/// Depth at the outer edge of the shelf, millimetres.
const SHELF_EDGE_MM: i32 = -180_000;

/// Base elevation across the shelf gradient, piecewise so that sea level
/// falls at [`SEA_LEVEL_AT`].
#[must_use]
pub fn graded_base_mm(continentality: i32) -> i32 {
    let t = continentality.clamp(0, CONTINENTALITY_FULL);
    // i64 throughout: the quadratic shelf term reaches -4.8e11 at the
    // abyssal end and overflows i32.
    let t = t as i64;
    let sea = SEA_LEVEL_AT as i64;
    let full = CONTINENTALITY_FULL as i64;
    let v = if t >= sea {
        // Coastal plain rising inland. It starts at COAST_BASE_MM rather than
        // zero: crust that is continental at all should sit clear of the
        // water, or a modest rift is enough to drown the whole interior.
        COAST_BASE_MM as i64
            + (CONTINENTAL_BASE_MM as i64 - COAST_BASE_MM as i64) * (t - sea) / (full - sea)
    } else {
        // Shelf near the coast, steepening away to the abyssal floor.
        let u = sea - t;
        SHELF_EDGE_MM as i64 * u / sea
            + (OCEANIC_BASE_MM as i64 - SHELF_EDGE_MM as i64) * u * u / (sea * sea)
    };
    i32::try_from(v.clamp(i64::from(i32::MIN), i64::from(i32::MAX))).unwrap_or(0)
}

/// Forces a cell to ocean when it lies within `margin` cells of the visible
/// map edge (`logic/01` invariant: every map-edge cell is ocean).
#[must_use]
pub const fn rim_forced_ocean(x: i32, y: i32, width: i32, height: i32, margin: i32) -> bool {
    x < margin || y < margin || x >= width - margin || y >= height - margin
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formation::tests::case;

    #[test]
    fn the_continent_mask_is_round_and_pinned() {
        let at = |dx, dy| continental_mask(1024 + dx, 1024 + dy, 2048, 2048);
        // A 3-4-5 triangle lies on one contour.
        assert_eq!(at(250, 0), at(150, 200));
        for (dx, dy) in [(100, 200), (300, 50), (280, 290)] {
            assert_eq!([at(-dx, dy), at(dx, -dy), at(dy, dx)], [at(dx, dy); 3]);
        }
        for x in [i32::MIN, -1, 0, 1, i32::MAX] {
            for (w, h) in [(0, 0), (-1, -1), (1, 1), (i32::MAX, i32::MAX)] {
                assert!((0..=1000).contains(&continental_mask(x, x, w, h)));
            }
        }
        let weights: Vec<_> = (0..=2048)
            .step_by(16)
            .flat_map(|x| [0, 80, 400, 700, 1024].map(|y| continental_mask(x, y, 2048, 1024 + y)))
            .collect();
        crate::golden::check("cont_mask", [case("weights", &weights)]);
    }
}
