//! The water-shaping passes on synthetic valleys (logic/02 §world-water).

use super::super::lattice::Lattice;
use super::*;
use crate::formation::tests::case;

const D: i64 = 39_062_500;

/// A valley draining east into the sea: a flat floor `floor_half` nodes
/// either side of the middle row, sides rising `side_mm` per node, the floor
/// falling `fall_mm` per node from 20 m (or `base_mm`).
fn valley(
    (w, h): (usize, usize),
    floor_half: i64,
    side_mm: i64,
    fall_mm: i64,
    base_mm: i64,
) -> Lattice {
    let mut g = Lattice::new(w, h, D).unwrap();
    for (i, v) in g.z.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        let off = (y as i64 - (h / 2) as i64).abs();
        // The faint tilt keeps the thalweg on the centreline.
        let z = base_mm
            + (w as i64 - 6 - x as i64) * fall_mm
            + (off - floor_half).max(0) * side_mm
            + off * 2;
        *v = if x + 6 >= w {
            -20_000
        } else if y == 0 || y + 1 == h || x == 0 {
            i32::try_from(z + 50_000).unwrap()
        } else {
            i32::try_from(z).unwrap()
        };
    }
    g
}

fn shaped(
    name: &str,
    mut g: Lattice,
    relief: &[u8],
    seed: u64,
    v9: bool,
) -> ((String, Vec<u8>), WaterFeatures) {
    let mut f = WaterFeatures::default();
    shape_recipe(&mut g, relief, seed, &mut f, v9).unwrap();
    (case(name, &(&f, g.z)), f)
}

#[test]
fn a_low_floodplain_meanders_and_leaves_oxbows() {
    // 47 x 16 km: a 0.3 permille floor 1.6 km wide between 2% sides.
    let g = valley((1_200, 400), 20, 800, 12, 20_000);
    let relief = vec![0_u8; g.z.len()];
    let (v7, f) = shaped("v7", g.clone(), &relief, 5, false);
    let st = f.stats;
    assert!(st.meander_spans >= 1 && st.oxbows >= 1, "{st:?}");
    assert!(f.sinks.iter().all(|s| s.kind == SinkKind::Oxbow));
    assert!(st.meander_course_q8 * 1000 / st.meander_valley_q8 >= 1_300);
    // Review 3.1-8: recipe 9 grades the belt to the bed before planing.
    let (v9, _) = shaped("v9", g, &relief, 5, true);
    crate::golden::check("form_meanders", [v7, v9]);
}

#[test]
fn a_piedmont_below_mountains_braids() {
    // Mountains upstream of x = 300, a 1% floor below them.
    let (w, h) = (900, 300);
    let g = valley((w, h), 1, 1_500, 390, 20_000);
    let relief: Vec<u8> = (0..w * h)
        .map(|i| if i % w < 300 { 255 } else { 0 })
        .collect();
    let (v7, f) = shaped("v7", g.clone(), &relief, 9, false);
    assert!(f.stats.braided_reaches >= 1, "{:?}", f.stats);
    let (v9, _) = shaped("v9", g, &relief, 9, true);
    crate::golden::check("form_braids", [v7, v9]);
}

#[test]
fn a_steep_valley_keeps_its_course() {
    let mut g = valley((600, 200), 10, 800, 800, 20_000);
    let before = g.z.clone();
    let mut f = WaterFeatures::default();
    shape_recipe(&mut g, &vec![0; 600 * 200], 5, &mut f, false).unwrap();
    assert_eq!((f.stats.meander_spans, f.stats.braided_reaches), (0, 0));
    assert_eq!(g.z, before);
}

#[test]
fn a_karst_valley_gets_a_closed_polje() {
    // A seed whose carbonate proxy covers the whole valley.
    let seed = (0..4_000_u64)
        .find(|&s| {
            let k = s ^ 0x4A55;
            (0..=10).all(|i| (0..=6).all(|j| karst::is_karst(k, i * 1_950, j * 1_950)))
        })
        .unwrap();
    // Too steep to meander, 45-140 m above the sea.
    let g = valley((500, 300), 10, 600, 195, 45_000);
    let (polje, f) = shaped("polje", g, &vec![0; 500 * 300], seed, false);
    assert_eq!(f.stats.poljes, 1, "{:?}", f.stats);
    assert!(f.sinks.iter().any(|s| s.kind == SinkKind::Karst));
    assert!(!f.dolines.is_empty());
    crate::golden::check("form_karst", [polje]);
}
