//! Integration tests of the population generator.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../../../tests/support/gate.rs"]
mod gate;
#[path = "../../../../tests/support/golden.rs"]
mod golden;
mod one;
mod pinned;
mod records;
mod settlements;
mod srd;

use serde_json::Value;
use tektomancer_npc::{sample, BuildingSpec, Generator, Npc, SettlementFunction as F};
use tektomancer_npc::{SettlementProfile, Tier};

const SEED: u64 = 0x5EED_0003;

type Place = (SettlementProfile, Vec<BuildingSpec>);

/// A sample settlement of `people` with its buildings.
fn place(tier: Tier, people: u32, wealth: u8, culture: &str, functions: &[F]) -> Place {
    let name = format!("{tier:?} of {people}");
    let id = u64::from(people);
    let profile = sample::profile(id, &name, tier, people, functions, wealth, culture);
    let buildings = sample::buildings(SEED, &profile);
    (profile, buildings)
}

fn hamlet() -> Place {
    let functions = [F::Farming, F::Pastoral];
    place(Tier::Hamlet, 60, 70, "heartland", &functions)
}

fn village() -> Place {
    let functions = [F::Farming, F::Market];
    place(Tier::Village, 420, 110, "highland", &functions)
}

fn town() -> Place {
    let functions = [F::Market, F::Crafting, F::Farming];
    place(Tier::Town, 1_500, 140, "heartland", &functions)
}

fn port() -> Place {
    let functions = [F::Port, F::Fishing, F::Market];
    place(Tier::Town, 2_400, 130, "coastal", &functions)
}

fn city() -> Place {
    let functions = [F::Capital, F::Market, F::Crafting, F::Port, F::Fortress];
    place(Tier::City, 9_000, 170, "southern", &functions)
}

fn everyone(g: &Generator) -> Vec<Npc> {
    g.ids().map(|id| g.npc(id).unwrap()).collect()
}

/// A bundled table, e.g. `srd/races.json`.
fn table(file: &str) -> Value {
    let path = format!("{}/data/{file}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The `key` of every row of a table that is a list.
fn keys(file: &str) -> Vec<String> {
    let rows = table(file);
    let key = |row: &Value| row["key"].as_str().unwrap().to_owned();
    rows.as_array().unwrap().iter().map(key).collect()
}
