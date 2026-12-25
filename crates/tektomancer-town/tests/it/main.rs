//! Town plans and their 5 ft blocks (logic/10).
#![allow(
    clippy::unwrap_used,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

mod blocks;
#[path = "../../../../tests/support/golden.rs"]
mod golden;
mod interiors;
mod pinned;
mod plan;

use std::sync::LazyLock;
use tektomancer_town::block::{self, TownBlock, Window};
use tektomancer_town::plan::{grid::SquareRect, square, TownPlan};
use tektomancer_town::{samples, BuildingFunction};

/// The sample plans at world seed 42, in `samples::NAMES` order.
static PLANS: LazyLock<Vec<TownPlan>> = LazyLock::new(|| {
    let plan = |name: &&str| {
        let (site, terrain) = samples::by_name(name).unwrap();
        tektomancer_town::generate(&site, &terrain, 42).unwrap()
    };
    samples::NAMES.iter().map(plan).collect()
});

static LIB: LazyLock<tektomancer_tactical::Library> = LazyLock::new(|| {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/tactical/placeholder"
    );
    tektomancer_tactical::Library::load(dir.as_ref()).unwrap()
});

/// A `side`-square window on the market.
fn market(p: &TownPlan, side: i64) -> Window {
    let (x, y) = square::square_of(p.focal.market);
    Window {
        x: x - side / 2,
        y: y - side / 2,
        w: side,
        h: side,
    }
}

/// The block `margin` squares around `r`.
fn around(p: &TownPlan, r: SquareRect, margin: i64) -> TownBlock {
    let (w, h) = (r.w() + 2 * margin, r.h() + 2 * margin);
    block::generate(
        p,
        Window {
            x: r.x0 - margin,
            y: r.y0 - margin,
            w,
            h,
        },
    )
    .unwrap()
}

/// Every sample building of one function.
fn every(f: BuildingFunction) -> impl Iterator<Item = (&'static TownPlan, SquareRect)> {
    let of = move |p: &'static TownPlan| {
        let those = p.buildings.iter().filter(move |b| b.function == f);
        those.map(move |b| (p, b.rect))
    };
    PLANS.iter().flat_map(of)
}
