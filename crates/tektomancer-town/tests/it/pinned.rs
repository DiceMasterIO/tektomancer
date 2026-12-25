//! Digests of plans, whole-town blocks and plan drawings.

use crate::{golden, LIB, PLANS};
use tektomancer_town::block::{self, fallback, TownFill, Window, MAX_WINDOW};
use tektomancer_town::plan::TownPlan;
use tektomancer_town::site::{SettlementFunction as S, TerrainInput, Tier, TownSite};
use tektomancer_town::{render, samples};

fn plan_bytes(p: &TownPlan) -> Vec<u8> {
    let kinds: Vec<u8> = p.grid.kind.iter().map(|&k| k as u8).collect();
    serde_json::to_vec(&(p.to_json().unwrap(), kinds, &p.grid.building, &p.bridges)).unwrap()
}

type Change = fn(&mut TownSite, &mut TerrainInput);

fn resize(site: &mut TownSite, tier: Tier, people: u32) {
    (site.tier, site.population) = (tier, people);
    site.buildings = samples::estimate_mix(tier, people, &site.functions);
}

fn trade(site: &mut TownSite, functions: &[S]) {
    site.functions = functions.to_vec();
    resize(site, site.tier, site.population);
}

/// Every tier, function, wall, river and wealth case, as changes to the
/// samples.
#[test]
fn plans() {
    const ALL: [S; 12] = [
        S::Farming,
        S::Pastoral,
        S::Fishing,
        S::Port,
        S::Market,
        S::Mining,
        S::Logging,
        S::Crafting,
        S::Fortress,
        S::Abbey,
        S::Crossing,
        S::Capital,
    ];
    let cases: [(&str, &str, u64, Change); 11] = [
        ("hamlet", "thornby", 7, |s, _| resize(s, Tier::Hamlet, 60)),
        ("large_village", "thornby", 43, |s, _| {
            resize(s, Tier::Village, 700);
        }),
        ("town", "thornby", 42, |s, _| resize(s, Tier::Town, 2500)),
        ("city", "aldermere", 3, |s, _| resize(s, Tier::City, 7000)),
        ("every_function", "aldermere", 42, |s, _| trade(s, &ALL)),
        ("abbey_village", "thornby", 42, |s, _| {
            trade(s, &[S::Abbey, S::Mining, S::Logging]);
        }),
        ("poor", "thornby", 42, |s, _| s.wealth = 20),
        ("rich_merchant", "aldermere", 42, |s, _| s.wealth = 250),
        ("sylvan_forest", "highcrag", 5, |s, _| {
            (s.culture, s.biome) = ("sylvan".into(), "boreal_forest".into());
        }),
        ("dry_and_roadless", "aldermere", 42, |_, t| {
            *t = TerrainInput::flat();
        }),
        ("no_buildings_asked", "saltwick", 9, |s, _| {
            s.buildings.clear();
        }),
    ];
    let mut out: Vec<(String, Vec<u8>)> = PLANS
        .iter()
        .zip(samples::NAMES)
        .map(|(p, name)| (name.to_owned(), plan_bytes(p)))
        .collect();
    for (case, base, seed, change) in cases {
        let (mut site, mut terrain) = samples::by_name(base).unwrap();
        change(&mut site, &mut terrain);
        let plan = tektomancer_town::generate(&site, &terrain, seed).unwrap();
        crate::plan::keeps_its_rules(&plan, &terrain);
        out.push((case.to_owned(), plan_bytes(&plan)));
    }
    golden::check("plans", out);
}

/// Streets, plots and every interior of each sample, with both fills.
#[test]
fn blocks() {
    let mut poor = PLANS[1].clone();
    for b in &mut poor.buildings {
        b.wealth = 40;
    }
    // Another test may have drawn the shared plan and so filled these.
    (poor.looks, poor.interior_salts) = Default::default();
    let mut cases = Vec::new();
    let named = PLANS
        .iter()
        .zip(samples::NAMES)
        .chain([(&poor, "thornby_poor")]);
    for (p, name) in named {
        let ((x, y), (w, h)) = (p.origin(), p.size());
        let win = Window {
            x,
            y,
            w: w.min(MAX_WINDOW),
            h: h.min(MAX_WINDOW),
        };
        for (fill, how) in [(TownFill::Wfc, "wfc"), (TownFill::Rules, "rules")] {
            let blk = block::generate_with(p, win, fill).unwrap();
            let resolved = fallback::resolve(&blk, &LIB, p.seed);
            resolved.layout.check(&LIB).unwrap();
            let bytes = (blk.to_json().unwrap(), blk.to_rules(), resolved.layout);
            cases.push((format!("{name}_{how}"), serde_json::to_vec(&bytes).unwrap()));
        }
    }
    golden::check("blocks", cases);
}

#[test]
fn drawings() {
    let cases = [0, 1].map(|i| {
        let p = &PLANS[i];
        let img = render::plan_png(p, render::auto_px(p, 512));
        (
            format!("{} {}x{}", samples::NAMES[i], img.width, img.height),
            img.data,
        )
    });
    golden::check("drawings", cases);
}
