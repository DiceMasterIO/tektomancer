//! Digests of the synthetic worlds, their societies and gazetteer pages.

use crate::{golden, lattice, BUILT};
use tektomancer_society::ctx::Ctx;
use tektomancer_society::output::to_json;
use tektomancer_society::tables::Tables;
use tektomancer_society::{economy, gazetteer};

#[test]
fn societies() {
    let cases = BUILT.iter().flat_map(|b| {
        let world = serde_json::to_vec(&b.world).unwrap();
        let society = to_json(&b.society).unwrap().into_bytes();
        [
            (format!("seed{} world", b.seed), world),
            (format!("seed{} society", b.seed), society),
        ]
    });
    golden::check("societies", cases);
}

#[test]
fn gazetteer_pages() {
    let cases = BUILT.iter().take(4).map(|b| {
        let page = gazetteer::render(&b.society, &b.world);
        (format!("seed{}", b.seed), page.into_bytes())
    });
    golden::check("gazetteer", cases);
}

/// Trade over 98,500 km of road keeps each supplier to its nearest markets.
#[test]
fn trade_reach_is_bounded_on_a_full_world() {
    let world = lattice();
    let tables = Tables::load().unwrap();
    let ctx = Ctx::new(7, &world, &tables).unwrap();
    let most = economy::trade::MARKETS;
    for i in 0..ctx.n() {
        let reach = ctx.graph.reach_nearest(i, 300_000, most);
        assert!(reach.dist.len() <= most + 1 && reach.prev.len() <= most);
    }
    let trade = serde_json::to_vec(&economy::run(&ctx).economy).unwrap();
    golden::check("trade", [("lattice".to_owned(), trade)]);
}
