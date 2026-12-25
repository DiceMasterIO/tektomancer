//! Integration tests of the society simulation (logic/06, logic/14).
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../../../tests/support/golden.rs"]
mod golden;
mod input;
mod pinned;
mod rules;
#[path = "../../../../tests/support/temp.rs"]
mod temp;

use std::sync::LazyLock;
use tektomancer_society::input::{Realm, Road, RoadClass, Tier, WorldSettlements};
use tektomancer_society::{simulate_society, synthetic, Society};

struct Built {
    seed: u64,
    world: WorldSettlements,
    society: Society,
}

/// The synthetic worlds of twenty seeds and their societies.
static BUILT: LazyLock<Vec<Built>> = LazyLock::new(|| {
    let seeds = [1, 42, 777, 90210]
        .into_iter()
        .chain((1..=16).map(|k| k * 37));
    seeds
        .map(|seed| {
            let world = synthetic::world(seed).unwrap();
            let society = simulate_society(seed, &world).unwrap();
            Built {
                seed,
                world,
                society,
            }
        })
        .collect()
});

/// A road of class `road` between two settlements.
fn road(id: u64, from: u64, to: u64, length_m: u64) -> Road {
    Road {
        id,
        class: RoadClass::Road,
        from,
        to: Some(to),
        to_edge: None,
        length_m,
        straight_m: length_m,
        new_m: length_m,
        segments: Vec::new(),
    }
}

/// 50 × 100 places 10 km apart, every tenth a market town, in 50 realms.
fn lattice() -> WorldSettlements {
    let base = synthetic::world(5).unwrap();
    let village = base
        .settlements
        .iter()
        .find(|s| s.tier == Tier::Village)
        .unwrap();
    let id = |x: u64, y: u64| y * 50 + x + 1;
    let mut w = WorldSettlements::default();
    for (y, x) in (0..100_u64).flat_map(|y| (0..50_u64).map(move |x| (y, x))) {
        let mut s = village.clone();
        (s.id, s.realm_id) = (id(x, y), 1 + (y / 10) * 5 + x / 10);
        s.name = format!("Place {}", s.id);
        (s.x_m, s.y_m) = (x.cast_signed() * 10_000, y.cast_signed() * 10_000);
        if (x + y) % 10 == 0 {
            (s.tier, s.population) = (Tier::Town, 2_000);
        }
        w.settlements.push(s);
        for (nx, ny) in [(x + 1, y), (x, y + 1)] {
            if nx < 50 && ny < 100 {
                let next = w.roads.len() as u64 + 1;
                w.roads.push(road(next, id(x, y), id(nx, ny), 10_000));
            }
        }
    }
    w.realms = (0..50)
        .map(|r| Realm {
            id: r + 1,
            name: format!("Realm {}", r + 1),
            seat: id(r % 5 * 10, r / 5 * 10),
            members: Vec::new(),
        })
        .collect();
    w
}
