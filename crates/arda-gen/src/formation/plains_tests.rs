//! Recipe-8 plains (logic/02 §fine-formation plains).

use super::*;
use crate::formation::tests::case;

const W: usize = 201;
const H: usize = 600;

/// A straight valley along x = 100 draining south to a sea row, its bed
/// falling `bed_mm` and its sides rising `side_mm` per 39 m cell.
fn valley(bed_mm: i32, side_mm: i32) -> Lattice {
    let mut g = Lattice::new(W, H, 39_062_500).unwrap();
    for (i, z) in g.z.iter_mut().enumerate() {
        let (x, y) = ((i % W) as i32, i / W);
        *z = if y == H - 1 {
            -2_000
        } else {
            2_000 + (H - 1 - y) as i32 * bed_mm + (x - 100).abs() * side_mm
        };
    }
    g
}

fn setting(belt_m: i64) -> impl Fn(i64, i64) -> Setting + Sync {
    move |_, _| Setting {
        belt_m,
        runoff_q8: 256,
        sink: false,
    }
}

#[test]
fn alluvial_floors_are_pinned() {
    // Side slopes of 1, 2 and 8 degrees on a 0.5 permille bed.
    let cases = [680, 1_360, 5_500].map(|side| {
        let mut g = valley(20, side);
        let n = alluvial_floors(&mut g, &setting(50), 7).unwrap();
        // A confined valley keeps its V shape.
        assert_eq!(n == 0 || g == valley(20, side), side == 5_500, "{side}");
        case(&format!("side{side}"), &(n, g.z))
    });
    crate::golden::check("form_plains", cases);
}

#[test]
fn hill_country_and_steep_channels_are_not_floored() {
    for (bed, belt_m) in [(20, 900), (1_600, 50)] {
        let mut g = valley(bed, 680);
        assert_eq!(alluvial_floors(&mut g, &setting(belt_m), 7).unwrap(), 0);
        assert_eq!(g, valley(bed, 680));
    }
}

#[test]
fn plains_ignore_the_thread_count() {
    let run = || {
        let mut g = valley(20, 680);
        apply(&mut g, &setting(50), 3).unwrap();
        g
    };
    let one = rayon::ThreadPoolBuilder::new().num_threads(1);
    assert_eq!(run(), one.build().unwrap().install(run));
}
