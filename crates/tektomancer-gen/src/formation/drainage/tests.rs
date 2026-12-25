use super::*;
use crate::formation::tests::case;

const W: usize = 60;
const H: usize = 45;

fn rim() -> Vec<u8> {
    (0..W * H)
        .map(|i| u8::from(i % W == 0 || i / W == 0 || i % W == W - 1 || i / W == H - 1))
        .collect()
}

fn pitted() -> Vec<i32> {
    (0..W * H)
        .map(|i| {
            let (x, y) = ((i % W) as i32, (i / W) as i32);
            x * 40 + i32::try_from(hash_2d(3, x, y) % 3000).unwrap()
        })
        .collect()
}

/// logic/02 lakes: after a fill every cell has a lower neighbour, the order
/// runs upstream first and no area is lost.
#[test]
fn fills_leave_no_pit_and_conserve_area() {
    let flags = rim();
    let (mut global, mut local) = (pitted(), pitted());
    let (mut next, mut closed) = (vec![0; W * H], vec![0; W * H]);
    fill(&mut global, W, H, &flags, 1, &mut next, &mut closed).unwrap();
    let (mut stamp, mut closed) = (vec![0; W * H], vec![0; W * H]);
    let scratch = (&mut stamp[..], &mut closed[..]);
    fill_local(&mut local, W, H, &flags, 1, scratch, true, None).unwrap();
    for z in [&global, &local] {
        assert!(pits(z, W, H, &flags).is_empty());
        assert!(z.iter().zip(pitted()).all(|(&a, b)| a >= b));
    }

    let mut rcv = vec![0; W * H];
    receivers(&global, W, H, &flags, 5, 40_000, &mut rcv);
    let (mut scratch, mut order) = (vec![0; W * H], vec![0; W * H]);
    upstream_order(&rcv, W, H, &mut scratch, &mut order);
    let mut area = vec![0; W * H];
    let weight = vec![1_u16; W * H];
    accumulate(&rcv, W, H, &order, 1, Some(&weight), &mut area);
    let outlets: u64 = (0..W * H)
        .filter(|&i| receiver_index(i, W, H, rcv[i]) == i)
        .map(|i| area[i])
        .sum();
    assert_eq!(outlets, (W * H) as u64);
    crate::golden::check(
        "form_drainage",
        [
            case("fill", &global),
            case("fill_local", &local),
            case("routing", &(rcv, order, area)),
        ],
    );
}

#[test]
fn an_enclosed_pocket_below_sea_is_not_sea() {
    // Sea on the west third; a -2 m pocket inside the land.
    let (w, h) = (30, 20);
    let mut z: Vec<i32> = (0..w * h)
        .map(|i| {
            if i % w < 10 {
                -5_000
            } else {
                3_000 + (i % w) as i32 * 100
            }
        })
        .collect();
    z[10 * w + 20] = -2_000;
    let mut flags = vec![0; w * h];
    open_sea_flags(&z, w, h, &mut flags);
    let fixed = [10 * w + 5, 10 * w + 20].map(|i| flags[i] & FIXED);
    assert_eq!(fixed, [FIXED, 0]);
    let (mut next, mut closed) = (vec![0; w * h], vec![0; w * h]);
    fill(&mut z, w, h, &flags, 1, &mut next, &mut closed).unwrap();
    assert!(z[10 * w + 20] > 0, "lifted to its spill");
}
