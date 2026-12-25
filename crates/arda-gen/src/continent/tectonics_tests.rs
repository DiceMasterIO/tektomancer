//! logic/01's boundary classification.

use super::*;

const ALL: u8 = Boundary::Collision as u8 | Boundary::Arc as u8 | Boundary::Rift as u8;

fn plate(id: u8, centre: (i32, i32), drift: (i32, i32), crust: CrustType) -> Plate {
    Plate {
        id,
        centre_x: centre.0,
        centre_y: centre.1,
        drift_x: drift.0,
        drift_y: drift.1,
        crust,
    }
}

fn continental(id: u8, centre: (i32, i32), drift: (i32, i32)) -> Plate {
    plate(id, centre, drift, CrustType::Continental)
}

fn rotate(p: Plate) -> Plate {
    Plate {
        centre_x: -p.centre_y,
        centre_y: p.centre_x,
        drift_x: -p.drift_y,
        drift_y: p.drift_x,
        ..p
    }
}

fn kinds(a: &Plate, neighbours: [Plate; 4]) -> u8 {
    boundary_kinds(a, neighbours.each_ref()).0
}

#[test]
fn a_boundary_takes_its_kind_from_crust_and_closing() {
    let a = continental(0, (0, 0), (0, 0));
    for (b, want) in [
        (continental(1, (4, 0), (-1, 0)), Boundary::Collision),
        (plate(1, (4, 0), (-1, 0), CrustType::Oceanic), Boundary::Arc),
        (continental(1, (4, 0), (1, 0)), Boundary::Rift),
    ] {
        let want = want as u8;
        assert_eq!(kinds(&a, [b, a, a, a]), want);
        assert_eq!(kinds(&b, [b, a, b, b]), want);
        let (a, b) = (rotate(a), rotate(b));
        assert_eq!(kinds(&a, [a, a, b, a]), want);
    }
    // Coincident centres and the same plate force nothing.
    let a = continental(0, (4, 4), (0, 0));
    let b = continental(1, (4, 4), (1, -1));
    assert_eq!((kinds(&a, [a; 4]), kinds(&a, [b; 4])), (0, 0));
    let a = continental(0, (i32::MIN, i32::MIN), (i32::MAX, i32::MAX));
    let b = continental(1, (i32::MAX, i32::MAX), (i32::MIN, i32::MIN));
    let want = Boundary::Collision as u8;
    assert_eq!(
        (kinds(&a, [b, a, a, a]), kinds(&b, [b, a, b, b])),
        (want, want)
    );
}

/// A drift along a diagonal interface forces nothing, however the raster
/// staircases it.
#[test]
fn a_tangential_pair_raises_no_relief() {
    let a = continental(0, (-4, -4), (0, 0));
    let b = continental(1, (4, 4), (-1, 1));
    assert_eq!(kinds(&a, [b, a, b, a]), 0);
    assert_eq!(kinds(&b, [b, a, b, a]), 0);
    let (ra, rb) = (rotate(a), rotate(b));
    assert_eq!(kinds(&ra, [ra, rb, rb, ra]), 0);
    let shifted = [a, b].map(|p| Plate {
        centre_x: p.centre_x + 8,
        centre_y: p.centre_y + 8,
        ..p
    });
    let sim = SimExtent {
        width: 16,
        height: 16,
    };
    assert!(run_tectonics(42, &shifted, sim, 1).iter().all(|&h| h == 0));
}

#[test]
fn a_mixed_junction_keeps_every_kind_in_any_order() {
    let a = continental(0, (0, 0), (0, 0));
    let n = [
        continental(1, (4, 0), (-1, 0)),
        plate(2, (-4, 0), (1, 0), CrustType::Oceanic),
        continental(3, (0, 4), (0, 1)),
        a,
    ];
    // Every permutation of the four neighbours.
    for code in 0..256_usize {
        let pick = [0, 2, 4, 6].map(|shift| (code >> shift) & 3);
        if (0..4).all(|k| pick.contains(&k)) {
            assert_eq!(kinds(&a, pick.map(|k| n[k])), ALL, "{pick:?}");
        }
    }
}

#[test]
fn belt_distances_are_euclidean_and_capped() {
    let mut mask = vec![BoundaryMask::default(); 13 * 13];
    mask[6 * 13 + 6] = BoundaryMask(Boundary::Collision as u8);
    let d = distance_to(&mask, Boundary::Collision, 13, 13, 9);
    let at = |x: usize, y: usize| d[y * 13 + x];
    assert_eq!(
        [at(11, 6), at(9, 10), at(7, 7), at(7, 8)],
        [5 * 1024, 5 * 1024, 1_448, 2_289]
    );
    for limit in [0, 1, 2] {
        let cap = (limit + 1) * 1024;
        let d = distance_to(&mask, Boundary::Collision, 13, 13, limit);
        assert_eq!((d[6 * 13 + 6], d[0]), (0, cap));
        let none = distance_to(&mask, Boundary::Rift, 13, 13, limit);
        assert!(none.iter().all(|&v| v == cap));
    }
}
