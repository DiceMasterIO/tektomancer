//! Memory is admitted before the server starts, and stays bounded
//! (logic/16 §api-memory).

use crate::http::{ask, config, fresh, get, plain, settled};
use crate::society;
use crate::temp::Temp;
use rayon::prelude::*;
use serde_json::json;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Barrier};
use tektomancer_people::people::{plan_bytes, plan_estimate};
use tektomancer_refine::{CellKey, Source, WorldSource};
use tektomancer_server::refine_source::{BoundedSource, REFINE_AREAS};
use tektomancer_server::tactical::block::BlockRequest;
use tektomancer_server::tactical::refine_blocks::block_bytes;
use tektomancer_server::{AppState, ServerConfig, MEMORY_CEILING_BYTES};
use tektomancer_settle::model::{Settlement, Tier};
use tektomancer_tactical::{layouts, TacticalLayout};

const MIB: u64 = 1 << 20;

#[test]
fn a_bad_configuration_refuses_to_start() {
    let scratch = Temp::new();
    let library = config(society::world::plain()).library;
    fs::copy(library.join("catalog.json"), scratch.join("catalog.json")).unwrap();
    let mapping = r#"{"format":"tektomancer-sheet-mapping","version":1,"name":"bad","base":"empty","rules":
        [{"to":"/size","from":"/sheet/size","convert":[{"op":"table","table":"sizes"}]}]}"#;
    fs::write(scratch.join("bad.json"), mapping).unwrap();
    let file = |name| scratch.join(name);
    let refused = |why: &str, edit: &dyn Fn(&mut ServerConfig)| {
        let mut config = config(society::world::plain());
        edit(&mut config);
        let refusal = AppState::open(&config).unwrap_err().to_string();
        assert!(refusal.contains(why), "{why}: {refusal}");
    };
    refused("budgets need", &|c| c.query.area_bytes = 16 << 30);
    refused("cannot hold one baked cell", &|c| c.bake_result_mib = 64);
    refused("world.json", &|c| c.world = file("none"));
    refused("tactical: ", &|c| c.library = file("none"));
    refused("image_missing", &|c| c.library = file(""));
    refused("mapping: ", &|c| c.sheet_mapping = Some(file("none")));
    refused("\"sizes\"", &|c| c.sheet_mapping = Some(file("bad.json")));
    refused("tile base 768 px", &|c| c.overview.tile_base_px = 768);
    refused("max overview", &|c| c.overview.max_quality_px = 100);
    // These fit alone, but not with the world.
    refused("plus this world", &|c| {
        let spare = MEMORY_CEILING_BYTES - c.admitted_bytes();
        c.query.area_bytes += usize::try_from(spare).unwrap();
    });
}

/// `--memory-mib` sizes every budget, down to one cell at 64 pixels a square.
#[test]
fn a_ceiling_fits_the_server_or_names_the_least() {
    let mut tight = config(society::world::plain());
    tight.memory_ceiling = Some(2_048 * MIB);
    let refusal = AppState::open(&tight).unwrap_err().to_string();
    let words: Vec<&str> = refusal.split(' ').collect();
    let least = words.iter().skip_while(|w| **w != "the").nth(1).unwrap();
    let least = least.parse::<u64>().unwrap() * MIB;
    let server = fresh(|c| c.memory_ceiling = Some(least));
    assert_eq!(server.ceiling, least);
    let spare = least - server.admitted - server.resident.total();
    assert!(spare < MIB, "{spare} bytes unused at the least ceiling");
    let cell = "/v1/tactical/cell/518/822.png";
    get(&server, &format!("{cell}?ppsq=64"));
    let large = ask(&server, &format!("GET {cell}?ppsq=128"));
    assert_eq!(large.refusal(), (413, "payload_too_large".into()));
}

/// Rule extras are maps of strings, many times their text in memory.
#[test]
fn a_town_block_is_charged_for_its_rule_extras() {
    let town = BlockRequest::cell(547, 656).with_apron(6, (1024 * 64, 2048 * 64));
    let mut block = settled().tactical.world_block(&town).unwrap();
    let charged = block_bytes(&block);
    let squares = &mut block.rules.as_mut().unwrap().squares;
    let extras = squares.iter_mut().filter_map(|s| s.ext.take()).count();
    assert!(extras > 1_000);
    assert!(charged - block_bytes(&block) >= extras * 632, "{charged}");
}

/// The areas read stay decoded while they fit, whoever reads them, and no
/// reader verifies the terrain file again: a large world once spent its
/// start on that.
#[test]
fn the_refine_source_keeps_a_bounded_number_of_areas() {
    let world = tektomancer::World::load(society::world::plain()).unwrap();
    let whole = WorldSource::new(&world).unwrap();
    let area = |i: i64| CellKey::new(i % 2 * 512 + 100, i / 2 * 512 + 200);
    let cells: Vec<_> = (0..8).map(area).collect();
    assert_eq!(cells.len(), REFINE_AREAS);
    let read = |s: &dyn Source, at: CellKey| {
        let water = (s.lake(at), s.edges_touching(at), s.pan(at));
        let ground = (s.cell(at), s.shore(at), s.thalweg(at));
        format!("{water:?} {ground:?} {:?}", s.fine_mm(at.x * 2, at.y * 2))
    };
    for (kept, opened) in [(8, 8), (6, 16)] {
        let bounded = BoundedSource::keeping(society::world::plain(), kept).unwrap();
        for &at in cells.iter().chain(&cells) {
            assert_eq!(read(&bounded, at), read(&whole, at));
        }
        assert_eq!(bounded.area_opens(), opened);
        let readers = Barrier::new(4);
        std::thread::scope(|scope| {
            for cells in cells.chunks(2) {
                let (bounded, readers) = (&bounded, &readers);
                scope.spawn(move || {
                    for _ in 0..20 {
                        readers.wait();
                        assert!(cells.iter().all(|&at| bounded.cell(at).is_ok()));
                    }
                });
            }
        });
        assert!(bounded.areas_share_layers());
        assert!(kept < 8 || bounded.area_opens() == opened);
    }
}

/// Draws wait for one another rather than pass the budget (but for the
/// newest plan), whether threads or thread pools ask, and draw what a world
/// with room draws.
#[test]
fn town_plans_are_drawn_within_their_budget() {
    let world = || tektomancer_people::World::open(society::settled()).unwrap();
    let (people, roomy) = (world(), world());
    let budget = 48 * MIB;
    people.set_plan_budget(budget);
    let villages = people.files.settlements.settlements.iter();
    let villages = villages.filter(|s| s.tier == Tier::Village).take(4);
    let villages: Vec<_> = villages.collect();
    let (held, drawn) = (AtomicU64::new(0), AtomicU64::new(0));
    let draw = |s: &&Settlement| {
        people.plan(s.id.get()).unwrap();
        drawn.fetch_add(1, Ordering::SeqCst);
    };
    std::thread::scope(|scope| {
        scope.spawn(|| villages.iter().rev().for_each(draw));
        scope.spawn(|| villages.par_iter().for_each(draw));
        while drawn.load(Ordering::SeqCst) < 8 {
            let (kept, drawing) = (people.cached_plan_bytes(), people.drawing_plan_bytes());
            held.fetch_max(kept.unwrap() + drawing.unwrap(), Ordering::SeqCst);
            std::thread::yield_now();
        }
    });
    assert!(held.into_inner() <= budget + people.largest_plan_drawn());
    assert_eq!(people.drawing_plan_bytes().unwrap(), 0);
    for s in villages {
        let [plan, same] = [&people, &roomy].map(|w| w.plan(s.id.get()).unwrap());
        assert_eq!(json!(*plan), json!(*same));
        let bytes = plan_bytes(plan.as_ref().as_ref().unwrap());
        assert!(bytes <= plan_estimate(s), "{:?}: {bytes}", s.id);
    }
}

#[test]
fn a_plan_is_drawn_once_for_everyone_asking() {
    let people = tektomancer_people::World::open(society::settled()).unwrap();
    let start = Barrier::new(4);
    let ask = || {
        start.wait();
        people.plan(42).unwrap()
    };
    let plans = std::thread::scope(|scope| {
        let asking = [(); 4].map(|()| scope.spawn(ask));
        asking.map(|a| a.join().unwrap())
    });
    assert!(plans[0].is_some());
    assert!(plans.iter().all(|p| Arc::ptr_eq(p, &plans[0])));
}

/// The size limits, and work a small body can hide: lights that cover the
/// map many times, crowds, and positions that overflow the compositor.
#[test]
fn layouts_are_drawn_up_to_their_limits() {
    let grass = |w, h| TacticalLayout::new("l", w, h, "grass");
    let named = |name: &str| TacticalLayout::new(name, 4, 4, "grass");
    let town = layouts::by_name("riverside").unwrap();
    let crowd = |n, x, y| {
        let mut layout = grass(4, 4);
        layout.placements = vec![town.placements[0].clone(); n];
        for prop in &mut layout.placements {
            (prop.x, prop.y) = (x, y);
        }
        layout
    };
    let lit = |n, x, y| {
        let mut layout = grass(4, 4);
        layout.lights = vec![town.lights[0]; n];
        for light in &mut layout.lights {
            (light.x, light.y, light.radius_ft) = (x, y, 10);
        }
        layout
    };
    for (drawn, refused, ppsq, status) in [
        (grass(204, 204), grass(204, 205), 16, 413),
        (grass(192, 128), grass(192, 129), 64, 413),
        (named(&"n".repeat(128)), named(&"n".repeat(129)), 64, 422),
        (named("a name"), named("a\nforged log line"), 64, 422),
        (crowd(128, 1.0, 1.0), crowd(129, 1.0, 1.0), 64, 413),
        (crowd(1, 20.0, -16.0), crowd(1, 20.1, 0.0), 64, 422),
        (crowd(1, -16.0, 20.0), crowd(1, 0.0, -16.1), 64, 422),
        (crowd(1, 0.0, 0.0), crowd(1, 0.0, f32::NAN), 64, 422),
        (lit(1, 20.0, -16.0), lit(1, 1e30, 0.0), 64, 422),
        (lit(16, 1.0, 1.0), lit(17, 1.0, 1.0), 64, 413),
    ] {
        let admit = |layout| plain().tactical.admit(layout, ppsq);
        let refusal = admit(&refused).unwrap_err();
        assert_eq!(refusal.classify().0.as_u16(), status, "{refusal}");
        assert!(admit(&drawn).is_ok(), "a little less than {refusal}");
    }
}
