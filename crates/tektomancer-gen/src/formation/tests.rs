//! Whole formation (logic/02 §fine-formation). `tests/golden_world.rs`
//! pins whole worlds; these pin islands that reach what MICRO does not.

use super::drainage::{fill, neighbour, open_sea_flags};
use super::*;

/// A pinned case of a debug-printable stage output.
pub(crate) fn case<T: std::fmt::Debug + ?Sized>(name: &str, value: &T) -> (String, Vec<u8>) {
    (name.to_string(), format!("{value:?}").into_bytes())
}

/// A `n x n` km grid, heights by offset from the centre.
fn grid(n: i32, height: impl Fn(i32, i32) -> i32) -> ContinentGrid {
    let heights = (0..n * n)
        .map(|i| height(i % n - n / 2, i / n - n / 2))
        .collect();
    ContinentGrid::from_heights(n, n, heights).unwrap()
}

/// A 2.4 km ridge in a rim of ocean.
fn island() -> ContinentGrid {
    grid(24, |x, y| match x * x + y * y {
        r2 @ ..=90 => 2_400_000 - r2 * 24_000 - (x * 3 + y).abs() * 20_000,
        _ => -200_000,
    })
}

/// A 3.6 km massif, well above the glacial equilibrium line.
fn massif() -> ContinentGrid {
    grid(40, |x, y| match x * x + y * y {
        r2 @ ..=289 => 3_600_000 - r2 * 12_000 - (x * 2 - y).abs() * 15_000,
        _ => -800_000,
    })
}

fn formed(grid: &ContinentGrid, seed: u64, size: u32, recipe: Recipe, band: (i16, i16)) -> Formed {
    let band = LatitudeBand::new(band.0, band.1);
    form_world(seed, 0, grid, (size, size), u128::MAX, recipe, band).unwrap()
}

fn pinned(name: &str, f: &Formed) -> (String, Vec<u8>) {
    case(name, &(&f.lattice.z, &f.shore, &f.water))
}

/// Land nodes with no lower neighbour that are not protected sinks.
fn pits(f: &Formed) -> usize {
    let g = &f.lattice;
    let (w, h, d) = (g.width, g.height, g.spacing_um);
    let mut flags = vec![0_u8; w * h];
    open_sea_flags(&g.z, w, h, &mut flags);
    let sink = |i: usize| {
        let (x, y) = ((i % w) as i64 * d, (i / w) as i64 * d);
        f.water.as_ref().is_some_and(|water| water.is_sink(x, y))
    };
    (0..w * h)
        .filter(|&i| {
            flags[i] == 0
                && g.z[i] > 0
                && !sink(i)
                && !(0..8).any(|k| neighbour(i, w, h, k).is_some_and(|j| g.z[j] < g.z[i]))
        })
        .count()
}

#[test]
fn island_recipes_are_pinned() {
    let grid = island();
    let cases = [Recipe::V5, Recipe::V6, Recipe::V7, Recipe::V9].map(|recipe| {
        let f = formed(&grid, 42, 513, recipe, (35, 55));
        // Recipe 5 publishes no shore layer or water forms.
        assert_eq!(f.shore.is_some(), recipe != Recipe::V5);
        assert_eq!(f.water.is_some(), recipe != Recipe::V5);
        pinned(&format!("v{}", recipe.version()), &f)
    });
    crate::golden::check("form_island", cases);
}

#[test]
fn formation_ignores_the_thread_count() {
    let grid = island();
    let run = || formed(&grid, 42, 513, Recipe::V9, (35, 55));
    let one = rayon::ThreadPoolBuilder::new().num_threads(1);
    let (a, b) = (run(), one.build().unwrap().install(run));
    assert_eq!((a.lattice, a.shore), (b.lattice, b.shore));
}

#[test]
fn a_massif_is_pinned_and_drains() {
    let f = formed(&massif(), 7, 1025, Recipe::V9, (44, 46));
    // logic/02 lakes: no closed pit outside the protected sinks.
    assert!(pits(&f) * 10_000 < f.lattice.z.len());
    crate::golden::check("form_massif", [pinned("v9", &f)]);
}

#[test]
fn a_dry_tectonic_basin_stays_closed() {
    // A 1.5 km rim around a 26 km basin, 300 m below the lowest saddle.
    let grid = grid(48, |x, y| match x * x + y * y {
        r2 if r2 > 484 => -300_000,
        r2 if r2 < 169 => 200_000,
        _ => 1_500_000,
    });
    let f = formed(&grid, 3, 1_229, Recipe::V7, (18, 24));
    // Filling against the open sea raises the basin centre.
    let (w, h) = (f.lattice.width, f.lattice.height);
    let mut flags = vec![0; w * h];
    open_sea_flags(&f.lattice.z, w, h, &mut flags);
    let mut filled = f.lattice.z.clone();
    let (mut next, mut closed) = (vec![0; w * h], vec![0; w * h]);
    fill(&mut filled, w, h, &flags, 0, &mut next, &mut closed).unwrap();
    let c = 614 * w + 614;
    assert!(filled[c] - f.lattice.z[c] >= 50_000);
    crate::golden::check("form_dry_basin", [pinned("v7", &f)]);
}

#[test]
fn admission_refuses_before_allocating() {
    let limit = |required| {
        Err(FormationError::ResourceLimit {
            required,
            limit: 1 << 20,
        })
    };
    let need = plan_recipe(513, 513, u128::MAX, Recipe::V9)
        .unwrap()
        .peak_bytes;
    let refused = form_world(
        42,
        0,
        &island(),
        (513, 513),
        1 << 20,
        Recipe::V9,
        LatitudeBand::new(35, 55),
    );
    assert_eq!(refused.map(|f| f.lattice), limit(need));
    assert_eq!(
        plan_recipe(1 << 17, 1 << 17, u128::MAX, Recipe::V9),
        Err(FormationError::ArithmeticOverflow)
    );
    // Review 3.1-6: every live byte per node is charged, and 600 x 1000 km
    // does not fit 16 GiB.
    let nodes = 4_097 * 4_097;
    for (recipe, per_node) in [
        (Recipe::V5, 39),
        (Recipe::V6, 42),
        (Recipe::V7, 44),
        (Recipe::V9, 44),
    ] {
        let peak = plan_recipe(4_097, 4_097, u128::MAX, recipe)
            .unwrap()
            .peak_bytes;
        assert!(peak >= nodes * per_node, "{recipe:?}: {peak}");
    }
    assert!(plan_recipe(15_368, 25_608, 16 << 30, Recipe::V7).is_err());
    let full = plan_recipe(12_808, 25_608, u128::MAX, Recipe::V9).unwrap();
    assert!(full.peak_bytes < 16 << 30);
}

/// The numbers a manifest records.
#[test]
fn recipe_numbers_match_the_manifest_constants() {
    use Recipe::{V5, V6, V7, V8, V9};
    assert_eq!([V5, V6, V7, V8, V9].map(Recipe::version), [5, 6, 7, 8, 9]);
    assert_eq!(tektomancer_core::FINE_TERRAIN_RECIPE_VERSION, V9.version());
    assert_eq!(
        tektomancer_core::FINE_TERRAIN_LATEST_RECIPE_VERSION,
        V9.version()
    );
}
