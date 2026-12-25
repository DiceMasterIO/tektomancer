//! Integer area relief keyed only by absolute cell coordinates.
//!
//! Four octave lattice spacings (40, 20, 10 and 5 cells) keep the finest
//! lattice at 500 m. The former fifth octave placed independent lattice
//! values only 200 m apart and dominated the number of tiny physical
//! depressions in the measured controls. This changes raw terrain; no water
//! body is removed or hidden. Its amplitude follows the surrounding 1 km
//! regional relief, independently of absolute land elevation (`logic/02`,
//! Regional detail correction).

pub(super) fn sample(seed: u64, x: i32, y: i32) -> i32 {
    crate::noise::fbm(seed, x, y, 40, 4)
}

#[cfg(test)]
mod tests {
    use super::sample;
    use crate::continent::surface::{
        abs_cell, boundary_height, coarse_height, refine_height, refinement_relief,
    };
    use crate::continent::ContinentGrid;
    use crate::formation::tests::case;
    use tektomancer_core::AreaCoord;

    fn regional(n: i32, height: impl Fn(i32, i32) -> i32) -> ContinentGrid {
        ContinentGrid {
            width: n,
            height: n,
            height_mm: (0..n * n).map(|i| height(i % n, i / n)).collect(),
        }
    }

    #[test]
    fn area_edges_name_the_same_cells() {
        // logic/01: neighbouring areas agree by construction.
        for (ax, ay) in (-2..=2).flat_map(|x| (-2..=2).map(move |y| (x, y))) {
            for off in 0..512 {
                assert_eq!(
                    abs_cell(AreaCoord::new(ax, ay), 512, off),
                    abs_cell(AreaCoord::new(ax + 1, ay), 0, off)
                );
                assert_eq!(
                    abs_cell(AreaCoord::new(ax, ay), off, 512),
                    abs_cell(AreaCoord::new(ax, ay + 1), off, 0)
                );
            }
        }
    }

    #[test]
    fn detail_keeps_sign_and_amplitude_at_extremes() {
        for x in [i32::MIN, -513, -1, 0, 511, i32::MAX] {
            for seed in [0, 42, u64::MAX] {
                assert!((-32_768..=32_767).contains(&sample(seed, x, -x.max(-1))));
                for coarse in [i32::MIN, -1, 0, 1, 1_500_000, i32::MAX] {
                    for relief in [i64::MIN, 0, 1, 90_000, i64::MAX] {
                        let h = refine_height(seed, coarse, relief, x, 7);
                        let amplitude = if coarse > 0 {
                            relief.clamp(0, 90_000)
                        } else {
                            1_500
                        };
                        assert_eq!(h > 0, coarse > 0);
                        assert!((i64::from(h) - i64::from(coarse)).abs() <= amplitude);
                    }
                }
            }
        }
        let extremes = [(i32::MIN, i32::MAX), (i32::MAX, i32::MIN)]
            .map(|(a, b)| refinement_relief(a, |_, _| b));
        assert_eq!(extremes, [i64::from(u32::MAX); 2]);
    }

    #[test]
    fn regional_surfaces_are_pinned() {
        // A flat surface gets no detail: height alone makes no hollows.
        for coarse in [1, 750_000, 2_500_000] {
            let relief = refinement_relief(coarse, |_, _| coarse);
            assert!((0..256).all(|x| refine_height(436_342, coarse, relief, x, 3) == coarse));
        }
        // An affine plane is preserved between the 1 km nodes.
        let plane = regional(10, |x, y| 300_000 + 30_000 * x + 10_000 * y);
        for (x, y) in (20..70).flat_map(|x| (20..70).map(move |y| (x, y))) {
            assert_eq!(coarse_height(&plane, x, y), 300_000 + 3_000 * x + 1_000 * y);
        }
        let window = |grid: &ContinentGrid| -> Vec<i32> {
            (0..900)
                .map(|i| boundary_height(42, grid, 125 + i % 30, 125 + i / 30))
                .collect()
        };
        let slope = |base| regional(64, move |x, y| base + x * 1_000 - y * 200);
        let quadratic = regional(64, |x, _| 750_000 + x * x * 1_000);
        let mountains = regional(64, |x, _| 100_000 + (x % 7) * 900_000);
        crate::golden::check(
            "cont_surface",
            [
                case("low_slope", &window(&slope(250_000))),
                case("high_slope", &window(&slope(1_750_000))),
                case("quadratic", &window(&quadratic)),
                case("mountains", &window(&mountains)),
                case("sea", &window(&slope(-90_000))),
            ],
        );
    }
}
