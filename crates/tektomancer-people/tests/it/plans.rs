//! Town plans on world terrain: pinned, clear of the rivers, and standing
//! down when they cannot house their people.

use crate::{golden, settled};
use tektomancer_people::{town, World};
use tektomancer_refine::water::{cell_channels, RiverWater};
use tektomancer_refine::CellKey;
use tektomancer_settle::model::{Settlement, Tier};
use tektomancer_town::TownPlan;

/// Refined river water over the plan's grid and a cell around it.
fn water_of(world: &World, plan: &TownPlan) -> RiverWater {
    let (x0, y0) = plan.origin();
    let (w, h) = plan.size();
    let span = |from: i64, len: i64| from.div_euclid(64) - 1..=(from + len).div_euclid(64) + 1;
    let cells = span(y0, h).flat_map(|cy| span(x0, w).map(move |cx| CellKey::new(cx, cy)));
    RiverWater::new(cells.flat_map(|cell| cell_channels(&world.src, cell).unwrap()))
}

/// The six largest riverine places, the city and a village away from water.
#[test]
fn town_plans_are_pinned_and_keep_off_rivers() {
    let world = World::open(settled()).unwrap();
    let mut all: Vec<&Settlement> = world.files.settlements.settlements.iter().collect();
    all.sort_by_key(|s| (std::cmp::Reverse(s.population), s.id.get()));
    let mut picked: Vec<_> = all.iter().filter(|s| s.riverine).take(6).collect();
    picked.extend(all.iter().find(|s| s.tier == Tier::City && !s.riverine));
    picked.extend(all.iter().find(|s| s.tier == Tier::Village && !s.riverine));
    let mut bridges = 0;
    let cases: Vec<_> = picked
        .into_iter()
        .filter_map(|s| {
            let plan = world.plan(s.id.get()).unwrap();
            let plan = plan.as_ref().as_ref()?;
            let water = water_of(&world, plan);
            let problems = tektomancer_town::plan::check::water(plan, &|x, y| water.is_water(x, y));
            assert!(problems.is_empty(), "{}: {problems:?}", s.name);
            bridges += plan.bridges.len();
            let json = plan.to_json().unwrap().into_bytes();
            Some((format!("{} {:?}", s.id, s.tier), json))
        })
        .collect();
    assert!(bridges > 0);
    golden::check("plans", cases);
}

#[test]
fn plan_window_grows_with_a_great_city() {
    let city = |people| Settlement::bare(1, 0, 0, Tier::City, people);
    let usual = town::plan_radius_m(Tier::City);
    assert_eq!(town::plan_radius_for(&city(8_000)), usual);
    // 120,000 people at 150 a hectare (logic/08 §landuse) fit inside.
    let r = town::plan_radius_for(&city(120_000));
    assert!(
        r > usual && std::f64::consts::PI * r * r / 10_000.0 >= 800.0,
        "{r}"
    );
}

#[test]
fn a_plan_housing_under_half_is_refused() {
    let (site, terrain) = tektomancer_town::samples::aldermere();
    let plan = tektomancer_town::generate(&site, &terrain, 7).unwrap();
    let housed = u32::try_from(town::housed(&plan)).unwrap();
    let usable = [housed, housed * 2, housed * 2 + 2].map(|people| town::usable(&plan, people));
    assert_eq!(usable, [true, true, false]);
    // Cottages the plan has no room for carry the settlement's wealth.
    let specs = town::plan_specs(&plan, housed + 40, 201);
    let off = specs
        .iter()
        .filter(|b| b.tags.iter().any(|t| t == "off_plan"));
    let wealth: Vec<u8> = off.map(|b| b.wealth).collect();
    assert!(!wealth.is_empty() && wealth.iter().all(|&w| w == 201));
}
