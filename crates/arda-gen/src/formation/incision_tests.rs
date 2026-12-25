//! The level step (logic/02 §fine-formation hillslopes).

use super::*;

/// Review 3.1-3: recipe 7 ties a small drop with the receiver, recipe 9
/// keeps a millimetre.
#[test]
fn recipe_9_incision_keeps_a_millimetre_of_drop() {
    let (zr, f) = (50_000, 2_000_000);
    for drop in [1, 5, 20] {
        let got = [false, true].map(|v9| implicit_step(zr + drop, zr, f, v9));
        assert_eq!(got, [zr, zr + 1], "drop {drop}");
    }
    let big = [false, true].map(|v9| implicit_step(zr + 100_000, zr, f, v9));
    assert_eq!(big[0], big[1]);
    assert!(big[0] > zr + 1);
}

#[test]
fn isqrt_is_the_exact_floor() {
    for v in [
        0,
        1,
        2,
        3,
        4,
        15,
        16,
        17,
        1 << 40,
        (1 << 62) + 12_345,
        u64::MAX >> 2,
    ] {
        let r = isqrt(v);
        assert!(r * r <= v && (r + 1).checked_mul(r + 1).is_none_or(|s| s > v));
    }
}
