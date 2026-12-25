use super::*;
use crate::formation::tests::case;

fn setting(exposure: u8, sediment: u8, rock: u8) -> Setting {
    Setting {
        exposure,
        sediment,
        hinterland_m: 0,
        nearshore_depth_mm: 5_000,
        rock,
        dist_m: 0,
    }
}

fn cell(land: bool, rise_m: i32, sea_share: i32, s: Setting) -> ShoreCell {
    ShoreCell {
        land,
        z_mm: if land { 2_000 } else { -1_000 },
        rise_m,
        sea_share,
        mouth_km2: 0,
        sand_body: false,
        delta: false,
        setting: s,
    }
}

/// logic/02 §fine-formation shore classes, and review 3.1-12.
#[test]
fn shore_cells_take_their_class() {
    use ShoreClass::{Cliff, Estuary, Marsh, RockyShore, SandBeach, ShingleBeach, TidalFlat};
    let land = |rise, share, exposure, sediment, rock| {
        cell(true, rise, share, setting(exposure, sediment, rock))
    };
    let point = land(3, 700, 120, 200, 120);
    let delta = |share, exposure| ShoreCell {
        delta: true,
        sand_body: true,
        ..land(2, share, exposure, 200, 120)
    };
    let mouth = |c, mouth_km2| ShoreCell { mouth_km2, ..c };
    let sea = cell(false, 0, 400, setting(120, 200, 120));
    let table = [
        (land(40, 500, 150, 30, 150), Cliff),
        (land(3, 350, 90, 20, 100), SandBeach),
        (land(6, 500, 200, 80, 160), ShingleBeach),
        (land(12, 600, 120, 20, 150), RockyShore),
        (land(2, 400, 30, 120, 120), Marsh),
        (cell(false, 0, 400, setting(30, 120, 120)), TidalFlat),
        (mouth(sea, 300), Estuary),
        // A low headland keeps a beach only at a mouth or on a sand body.
        (point, RockyShore),
        (mouth(point, 40), SandBeach),
        (
            ShoreCell {
                sand_body: true,
                ..point
            },
            SandBeach,
        ),
        (land(3, 500, 120, 200, 120), SandBeach),
        (delta(400, 60), Marsh),
        (delta(700, 160), SandBeach),
    ];
    for (k, (c, want)) in table.iter().enumerate() {
        assert_eq!(classify_recipe(c, false), *want, "row {k}");
    }
    // Recipe 9 needs real exposure for a cliff.
    let sheltered = land(20, 500, 40, 30, 150);
    assert_eq!(classify_recipe(&sheltered, false), Cliff);
    assert_ne!(classify_recipe(&sheltered, true), Cliff);
    assert_eq!(classify_recipe(&land(40, 500, 150, 30, 150), true), Cliff);
}

/// A coast at y = 200 rising 5 m per 100 m inland, with a 120 m ridge
/// 150 m back from the waterline: a gentle coast below a steep hill.
fn gentle_coast_below_a_hill() -> Lattice {
    let (w, h) = (512, 512);
    let mut g = Lattice::new(w, h, 39_062_500).unwrap();
    for y in 0..h {
        for x in 0..w {
            let inland_m = (200 - y as i64) * 39;
            g.z[y * w + x] = if inland_m < 0 {
                -6_000
            } else if inland_m >= 150 {
                120_000
            } else {
                i32::try_from(500 + inland_m * 50).unwrap()
            };
        }
    }
    g
}

#[test]
fn surveyed_coasts_are_pinned() {
    // A 40 m plateau in the north with a barrier strip offshore.
    let (w, h) = (512, 512);
    let mut g = Lattice::new(w, h, 39_062_500).unwrap();
    let mut barrier = Vec::new();
    for (i, z) in g.z.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        *z = if y < 200 {
            40_000
        } else if (260..266).contains(&y) && (100..400).contains(&x) {
            barrier.push(i as u32);
            2_000
        } else {
            -8_000
        };
    }
    let built = Builders {
        barrier_cells: &barrier,
        ..Builders::default()
    };
    let strip = survey_recipe(&g, 100_000_000, 3, &built, false).unwrap();
    assert_eq!(strip.islands.len(), 1);
    assert_eq!(strip.islands[0].cause, IslandCause::Barrier);

    let g = gentle_coast_below_a_hill();
    let [v7, v9] = [false, true]
        .map(|v9| survey_recipe(&g, 100_000_000, 3, &Builders::default(), v9).unwrap());
    // Review 3.1-12: a gentle coast below a hill is not a cliff in recipe 9.
    assert!(v7.classes.contains(&ShoreClass::Cliff));
    assert!(!v9.classes.contains(&ShoreClass::Cliff));
    crate::golden::check(
        "form_shore",
        [
            case("barrier", &strip),
            case("gentle_v7", &v7),
            case("gentle_v9", &v9),
        ],
    );
}
