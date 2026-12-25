//! The 1 km continent stage (logic/01).

use super::*;
use crate::formation::tests::case;

#[test]
fn supplied_heights_are_kept_and_bad_shapes_refused() {
    let grid = ContinentGrid::from_heights(2, 2, vec![-17, 23, 41, 59]).unwrap();
    let got = [(0, 0), (1, 0), (-1, 2), (2, 2)].map(|(x, y)| grid.get(x, y).raw());
    assert_eq!(got, [-17, 23, 41, 59]);
    assert_eq!(grid.land_fraction_permille(), 750);
    for (w, h, len) in [(0, 2, 0), (-2, -2, 4), (2, 2, 3), (i32::MAX, 2, 0)] {
        let refused = ContinentGrid::from_heights(w, h, vec![0; len]);
        assert_eq!(refused, Err(ContinentGridError), "{w}x{h}");
    }
}

#[test]
fn continent_profiles_are_pinned_with_ocean_rims() {
    let config = GenerateConfig::MICRO;
    let profiles = [
        ("plain", generate_continent(42, config)),
        ("fine", generate_continent_attempt_fine(42, config, 0)),
        ("formed", generate_continent_attempt_formed(42, config, 0)),
        ("seed7", generate_continent_attempt(7, config, 1)),
    ];
    let cases = profiles.map(|(name, g)| {
        let (w, h) = (g.width(), g.height());
        assert_eq!((w, h), (102, 204));
        // logic/01: every map-edge cell is ocean.
        let edge = |i: i32| (i % w == 0) || (i % w == w - 1) || i / w == 0 || i / w == h - 1;
        assert!((0..w * h)
            .filter(|&i| edge(i))
            .all(|i| g.get(i % w, i / w).raw() < 0));
        case(name, &g)
    });
    crate::golden::check("cont_profiles", cases);
}
