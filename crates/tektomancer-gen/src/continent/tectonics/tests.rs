#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]
use super::*;
use crate::continent::plates::seed_plates;
use crate::formation::tests::case;

#[test]
fn uplift_is_pinned() {
    let sim = SimExtent {
        width: 125,
        height: 250,
    };
    let plates = seed_plates(42, sim, 0);
    let profiles = [
        ("legacy", Profile::Legacy),
        ("fine", Profile::Fine),
        ("formed", Profile::Formed),
    ];
    let mut cases: Vec<_> = profiles
        .into_iter()
        .map(|(name, p)| case(name, &run(42, &plates, sim, 20, p)))
        .collect();
    let crest: Vec<_> = (0..64).map(|x| crest_weight_q10(42, x, 12)).collect();
    assert!(crest.iter().all(|w| (224..=1824).contains(w)));
    cases.push(case("crest_weights", &crest));
    crate::golden::check("cont_uplift", cases);
}

#[test]
fn fine_rift_floors_keep_their_depth_order() {
    let input = [-100_000, -500_000, -1_000_000, -2_000_000, 2_600_000];
    let (mut legacy, mut fine) = (input, input);
    normalise(&mut legacy);
    normalise_fine(&mut fine, &input);
    assert_eq!(legacy[1..4], [-220_000; 3]);
    assert!(fine[..4].windows(2).all(|w| w[0] > w[1]));
    assert!(fine[..4].iter().all(|&h| h > -220_000 && h < 0));
    assert_eq!(fine[4], 2_600_000);
    let mut extremes = [i32::MIN, 1];
    normalise_fine(&mut extremes, &[i32::MIN, 1]);
    assert!((-220_000..0).contains(&extremes[0]));
    let mut rift = [-2_000_000, -1_000_000, 0];
    normalise_fine(&mut rift, &[-2_000_000, -1_000_000, 0]);
    assert!(rift[0] < rift[1] && rift[1] < 0);
}

#[test]
fn a_belt_falls_evenly_to_zero_at_its_width() {
    assert_eq!([0, 40 * 1024, 41 * 1024].map(|d| belt(d, 40)), [1024, 0, 0]);
    let mut kinds = vec![BoundaryMask::default(); 31 * 5];
    for y in 0..5 {
        kinds[y * 31 + 15] =
            BoundaryMask(Boundary::Collision as u8 | Boundary::Arc as u8 | Boundary::Rift as u8);
    }
    for (want, width) in [
        (Boundary::Collision, COLLISION_BELT),
        (Boundary::Arc, ARC_BELT),
        (Boundary::Rift, RIFT_BELT),
    ] {
        let d = distance_to(&kinds, want, 31, 5, width);
        let mut previous = 1024;
        for off in 1..=width {
            let at = |x: i32| d[(2 * 31 + x) as usize];
            assert_eq!((at(15 - off), at(15 + off)), (off * 1024, off * 1024));
            let height = belt(off * 1024, width);
            assert!(height <= previous && (height > 0 || off >= width - 1));
            previous = height;
        }
        assert_eq!(previous, 0, "{want:?}");
    }
}
