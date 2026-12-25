//! Voronoi plate seeding (`logic/01` step 1).

use super::SIM_CELL_KM;
use crate::noise::{fbm, hash_2d};
use rand_core::RngCore;
use tektomancer_core::{rng, SeedKey, Stage, Tier};

/// The 4 km simulation domain, roughly twice the visible continent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SimExtent {
    /// Domain width in 4 km cells.
    pub width: i32,
    /// Domain height in 4 km cells.
    pub height: i32,
}

impl SimExtent {
    /// The domain of a `vis_w x vis_h` km continent: twice its size, at least
    /// 8 cells a side.
    pub(super) fn around(vis_w: i32, vis_h: i32) -> Self {
        Self {
            width: (vis_w * 2 / SIM_CELL_KM).max(8),
            height: (vis_h * 2 / SIM_CELL_KM).max(8),
        }
    }

    /// Kilometres from the domain's west and north edges to the visible
    /// continent in its centre.
    pub(super) fn margin_km(self, vis_w: i32, vis_h: i32) -> (i32, i32) {
        (
            (self.width * SIM_CELL_KM - vis_w) / 2,
            (self.height * SIM_CELL_KM - vis_h) / 2,
        )
    }
}

/// Sim cells per plate. Calibrated so a 250x500 km continent gets the 8-14
/// plates that produce Earth-like hypsometry, then held constant per unit
/// area for every other size.
const CELLS_PER_PLATE: i64 = 2_800;

/// Whether a plate carries continental or oceanic crust.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrustType {
    /// Thick, buoyant crust — sits above sea level once isostasy applies.
    Continental,
    /// Thin, dense crust — sits well below sea level.
    Oceanic,
}

/// One tectonic plate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plate {
    /// Plate identifier, used as the Voronoi label.
    pub id: u8,
    /// Voronoi site column on the 4 km grid.
    pub centre_x: i32,
    /// Voronoi site row on the 4 km grid.
    pub centre_y: i32,
    /// Crust type.
    pub crust: CrustType,
    /// Drift per step, columns.
    pub drift_x: i32,
    /// Drift per step, rows.
    pub drift_y: i32,
}

/// Seeds 8-14 plates as Voronoi sites, forcing the domain rim oceanic so map
/// edges are guaranteed ocean (`logic/01` step 1, mockup Q22).
///
/// `attempt` is the validation reroll counter (`logic/01` §Q9): a rejected
/// continent is regenerated from a derived subseed, not from a new seed.
#[must_use]
#[allow(clippy::cast_possible_wrap)]
pub fn seed_plates(seed: u64, sim: SimExtent, attempt: u8) -> Vec<Plate> {
    seed_plates_with_zones(seed, sim, attempt, false)
}

/// Recipe-5 plates (logic/02 §fine-formation continent): crust zones by an
/// elliptical radius with a per-plate jitter instead of the Chebyshev
/// square, whose straight axis-aligned zone edges became rectangular
/// collision belts and basins. The random draws are identical, so plate
/// count, centres and drifts match [`seed_plates`].
#[must_use]
pub fn seed_plates_round(seed: u64, sim: SimExtent, attempt: u8) -> Vec<Plate> {
    seed_plates_with_zones(seed, sim, attempt, true)
}

#[allow(clippy::cast_possible_wrap)]
fn seed_plates_with_zones(seed: u64, sim: SimExtent, attempt: u8, round: bool) -> Vec<Plate> {
    let mut r = rng(
        seed,
        SeedKey::new(Tier::Continent, Stage::Plates, 0, 0, attempt),
    );
    // Plate count scales with domain area, so boundary density — and with it
    // the spacing of mountain belts — is the same on a small continent and a
    // large one. A fixed count made the default 500x1000 km world a flat
    // plain while a quarter-size one came out properly mountainous.
    let cells = i64::from(sim.width) * i64::from(sim.height);
    let base = (cells / CELLS_PER_PLATE).clamp(8, 220);
    let spread = (base / 3).max(1);
    let count = base + i64::from(r.next_u32() % u32::try_from(spread).unwrap_or(1));
    // Plate ids are `u8`. A draw above 255 fell back to 8 plates (review
    // 3.2-9); it is capped at 255 instead. Draws up to 255 are unchanged.
    let count = u8::try_from(count.min(255)).unwrap_or(u8::MAX);

    (0..count)
        .map(|id| {
            let centre_x = (r.next_u32() % sim.width.unsigned_abs()) as i32;
            let centre_y = (r.next_u32() % sim.height.unsigned_abs()) as i32;

            // Crust follows position: the core of the domain is continental,
            // the rim oceanic, and the band between them is mixed. Leaving it
            // to chance meant the central plates were sometimes all oceanic
            // and the continent simply failed to exist — attempt 0 of the
            // micro world came out 37 per mille land.
            let nx = (i64::from(centre_x) * 2 - i64::from(sim.width)).abs() * 1024
                / i64::from(sim.width.max(1));
            let ny = (i64::from(centre_y) * 2 - i64::from(sim.height)).abs() * 1024
                / i64::from(sim.height.max(1));
            let radius = if round {
                // Euclidean radius (1024 at the domain edge midpoint, like
                // the square's), jittered ±12% per plate so the core outline
                // is irregular rather than an ellipse.
                let euclid = (nx * nx + ny * ny).isqrt();
                let jitter = i64::from(hash_2d(seed ^ 0x0C0E, i32::from(id), 7) % 245) - 122;
                euclid * (1_024 + jitter) / 1_024
            } else {
                nx.max(ny)
            };
            // The shared stream draws a margin coin exactly when the square
            // rule puts the plate in the margin band; round zones keep that
            // draw so every later centre and drift is unchanged, and decide
            // their own margin plates by a per-plate hash instead.
            let square = nx.max(ny);
            let coin = if (420..=820).contains(&square) {
                Some(r.next_u32())
            } else {
                None
            };
            let margin_oceanic = if round {
                hash_2d(seed ^ 0x0C0F, i32::from(id), 11).is_multiple_of(3)
            } else {
                coin.is_some_and(|c| c.is_multiple_of(3))
            };
            let crust = if radius < 420 {
                CrustType::Continental
            } else if radius > 820 {
                CrustType::Oceanic
            } else if margin_oceanic {
                // Mixed margin: continental about two times in three, which
                // gives the ragged coast and the offshore islands.
                CrustType::Oceanic
            } else {
                CrustType::Continental
            };

            Plate {
                id,
                centre_x,
                centre_y,
                crust,
                drift_x: (r.next_u32() % 5) as i32 - 2,
                drift_y: (r.next_u32() % 5) as i32 - 2,
            }
        })
        .collect()
}

/// Nearest-site Voronoi assignment over a *warped* coordinate.
///
/// Raw Voronoi gives straight-line plate boundaries, and since the coast
/// follows those boundaries the continent comes out as a polygon. Warping the
/// lookup position by low-frequency noise before the nearest-site search
/// bends the boundaries without changing which plates exist.
#[must_use]
pub fn plate_of_warped(seed: u64, plates: &[Plate], x: i32, y: i32) -> u8 {
    let wx = x + fbm(seed ^ 0x0057_A9F1, x, y, 24, 3) * 7 / 32_768;
    let wy = y + fbm(seed ^ 0x00B4_11E3, x, y, 24, 3) * 7 / 32_768;
    plate_of(plates, wx, wy)
}

/// Recipe-5 plate lookup (logic/02 §fine-formation continent): the shared
/// warp plus a low-frequency octave (±48 km at a 256 km period, peak slope
/// ≈ 0.3, so the mapping never folds). Plate interiors keep their identity
/// while the ~150 km straight Voronoi edges become curved margins.
#[must_use]
pub fn plate_of_warped_round(seed: u64, plates: &[Plate], x: i32, y: i32) -> u8 {
    let wx = x
        + fbm(seed ^ 0x0057_A9F1, x, y, 24, 3) * 7 / 32_768
        + fbm(seed ^ 0x0157_A9F1, x, y, 128, 2) * 30 / 32_768;
    let wy = y
        + fbm(seed ^ 0x00B4_11E3, x, y, 24, 3) * 7 / 32_768
        + fbm(seed ^ 0x01B4_11E3, x, y, 128, 2) * 30 / 32_768;
    plate_of(plates, wx, wy)
}

/// The plate owning every cell of the domain, row-major, over the warp of
/// [`plate_of_warped_round`] when `round` and of [`plate_of_warped`] otherwise.
pub(super) fn owners(seed: u64, plates: &[Plate], sim: SimExtent, round: bool) -> Vec<u8> {
    let owner = if round {
        plate_of_warped_round
    } else {
        plate_of_warped
    };
    (0..sim.height)
        .flat_map(|y| (0..sim.width).map(move |x| owner(seed, plates, x, y)))
        .collect()
}

/// Nearest-site Voronoi assignment. Ties break toward the lower plate id, so
/// the result never depends on iteration order (§Q4).
#[must_use]
pub fn plate_of(plates: &[Plate], x: i32, y: i32) -> u8 {
    let mut best_id = 0u8;
    let mut best_d2 = i64::MAX;
    for p in plates {
        let dx = i64::from(x - p.centre_x);
        let dy = i64::from(y - p.centre_y);
        let d2 = dx * dx + dy * dy;
        if d2 < best_d2 {
            best_d2 = d2;
            best_id = p.id;
        }
    }
    best_id
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formation::tests::case;

    fn sim(width: i32, height: i32) -> SimExtent {
        SimExtent { width, height }
    }

    #[test]
    fn seeded_plates_are_pinned() {
        let s = sim(51, 102);
        for seed in 0..20 {
            // logic/01 step 1: 8 to 14 plates.
            let n = seed_plates(seed, s, 0).len();
            assert!((8..=14).contains(&n), "seed {seed}: {n}");
        }
        let plates = seed_plates(42, s, 0);
        // Core continental and rim oceanic, so a continent always exists.
        for p in &plates {
            let off = |c: i32, len: i32| (i64::from(c) * 2 - i64::from(len)).abs() * 1024;
            let radius = (off(p.centre_x, s.width) / i64::from(s.width))
                .max(off(p.centre_y, s.height) / i64::from(s.height));
            if !(420..=820).contains(&radius) {
                assert_eq!(p.crust == CrustType::Continental, radius < 420, "{}", p.id);
            }
        }
        let owners: Vec<_> = (0..s.width * s.height)
            .map(|i| plate_of(&plates, i % s.width, i / s.width))
            .collect();
        let big = sim(250, 500);
        crate::golden::check(
            "cont_plates",
            [
                case("small", &plates),
                case("owners", &owners),
                case("square", &seed_plates(42, big, 0)),
                case("round", &seed_plates_round(42, big, 0)),
            ],
        );
    }

    /// Review 3.2-9: large domains draw up to 292 plates; the count is capped
    /// at 255, the most a `u8` id can name.
    #[test]
    fn very_large_domains_keep_their_plate_count() {
        let big = sim(900, 900);
        let counts: Vec<usize> = (0..64).map(|s| seed_plates(s, big, 0).len()).collect();
        assert!(counts.iter().all(|n| (220..=255).contains(n)), "{counts:?}");
        assert!(counts.contains(&255));
        assert!(seed_plates(3, big, 0).windows(2).all(|w| w[0].id < w[1].id));
    }
}
