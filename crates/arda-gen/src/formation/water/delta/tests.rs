use super::*;
use crate::formation::tests::case;
use crate::formation::water::WaterStats;

fn built(name: &str, mut g: Lattice, macro_mm: &[i32]) -> ((String, Vec<u8>), WaterStats, Lattice) {
    let mut f = WaterFeatures::default();
    build(&mut g, macro_mm, &vec![0; macro_mm.len()], 9, &mut f, None).unwrap();
    (case(name, &(&f, &g.z)), f.stats, g)
}

/// A drowned valley reaching 30 cells inland of a low coast at y = 100,
/// with a coastal ridge so the plain drains only by the valley.
fn ria() -> (Lattice, Vec<i32>) {
    let (w, h) = (257, 260);
    let mut g = Lattice::new(w, h, 156_250_000).unwrap();
    let mut macro_mm = vec![0; w * h];
    for (i, z) in g.z.iter_mut().enumerate() {
        let (x, y) = (i % w, (i / w) as i32);
        let off = (x as i32 - 128).abs();
        macro_mm[i] = if y >= 100 { -20_000 } else { 10_000 };
        *z = if x == 0 || x == w - 1 || y as usize == h - 1 {
            -50_000
        } else if y >= 100 {
            -5_000 - (y - 100) * 200
        } else if y >= 70 && off <= 2 {
            -3_000
        } else if y >= 90 {
            60_000
        } else {
            2_000 + (100 - y) * 300 + off * 400
        };
    }
    (g, macro_mm)
}

/// A funnel of about 1,150 km² draining to one mouth, a 5 m shelf beyond.
fn funnel() -> (Lattice, Vec<i32>) {
    let (w, h) = (600, 900);
    let mut g = Lattice::new(w, h, 58_593_750).unwrap();
    let mut macro_mm = vec![0; w * h];
    for (i, z) in g.z.iter_mut().enumerate() {
        let (x, y) = (i % w, (i / w) as i32);
        macro_mm[i] = if y >= 560 { -5_000 } else { 10_000 };
        *z = if x == 0 || x == w - 1 || y as usize == h - 1 {
            -50_000
        } else if y >= 560 {
            -5_000
        } else {
            2_000 + (560 - y) * 20 + (x as i32 - 300).abs() * 60
        };
    }
    (g, macro_mm)
}

#[test]
fn river_deltas_are_pinned() {
    let (g, macro_mm) = ria();
    let (bayhead, st, g) = built("bayhead", g, &macro_mm);
    assert_eq!(st.deltas, 1, "{st:?}");
    assert!(g.z[95 * 257 + 128] > 0, "a bayhead plain");

    let (g, macro_mm) = funnel();
    let (islands, st, g) = built("islands", g, &macro_mm);
    assert_eq!((st.deltas, st.delta_islands), (1, 1), "{st:?}");
    // The domain rim stays open sea.
    assert!((0..600).all(|x| (848..900).all(|y| g.z[y * 600 + x] <= 0)));
    crate::golden::check("form_delta", [bayhead, islands]);
}

#[test]
fn large_rivers_build_deltas_on_steeper_coasts() {
    let limits = [150, 1_000, 1_500, 2_000].map(coast_limit_q8);
    assert_eq!(limits, [LOW_COAST_Q8, LOW_COAST_Q8, 130, MODERATE_COAST_Q8]);
}
