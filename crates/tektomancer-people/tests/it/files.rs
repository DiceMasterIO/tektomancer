//! Reading stored files: lazy notables, stale stamps and bad input.

use crate::temp::Temp;
use crate::{copy_settled, settled, simulated, society_files, stored, written};
use tektomancer_people::people::check_stamps;
use tektomancer_people::shared::SharedSource;
use tektomancer_people::{PeopleError, SocietyFiles, World};

#[test]
fn notables_are_read_one_settlement_at_a_time() {
    let file = stored();
    let dir = Temp::new();
    let (path, notables) = written(&file, &dir);
    assert_eq!(
        (notables.len(), notables.loaded()),
        (file.settlements.len(), 0)
    );
    // Still one JSON document of the same shape.
    let whole: tektomancer_people::NotablesFile = tektomancer_people::files::read(&path).unwrap();
    assert_eq!(whole.settlements, file.settlements);
    let s = file
        .settlements
        .iter()
        .find(|s| !s.npcs.is_empty())
        .unwrap();
    let npc = &s.npcs[0];
    assert_eq!(
        notables.notable(npc.id).unwrap().unwrap(),
        (npc, s.settlement_id)
    );
    assert_eq!(notables.of(s.settlement_id.get()).unwrap().unwrap(), s);
    assert_eq!(notables.loaded(), 1);
    // A format-1 file (pretty, no index) is still read.
    let mut old = file.clone();
    old.format_version = 1;
    std::fs::write(&path, serde_json::to_vec_pretty(&old).unwrap()).unwrap();
    let old = tektomancer_people::Notables::open(&path).unwrap();
    assert_eq!(old.notable(npc.id).unwrap().unwrap().0, npc);
}

#[test]
fn files_from_another_settle_run_are_refused() {
    let society_dir = settled().join("society");
    let files = society_files();
    let society = simulated();
    let dir = Temp::new();
    let (_, fresh) = written(&stored(), &dir);
    check_stamps(&society_dir, &files, Some(&society), Some(&fresh)).unwrap();

    let mut other = society.clone();
    other.settle_stamp = Some("0".repeat(32));
    let mut unstamped = stored();
    unstamped.settle_stamp = None;
    let old = Temp::new();
    let (_, unstamped) = written(&unstamped, &old);
    let mut moved = files.clone();
    moved.settlements.stamp.as_mut().unwrap().world_json = "f".repeat(32);
    for (result, file, remedy) in [
        (
            check_stamps(&society_dir, &files, Some(&other), Some(&fresh)),
            "society.json",
            "tektomancer society build",
        ),
        (
            check_stamps(&society_dir, &files, Some(&society), Some(&unstamped)),
            "notables.json",
            "tektomancer society build",
        ),
        (
            check_stamps(&society_dir, &moved, None, None),
            "",
            "tektomancer settle",
        ),
    ] {
        let message = result.unwrap_err().to_string();
        assert!(
            message.contains(file) && message.contains(remedy),
            "{message}"
        );
    }
}

/// The settled world's inputs, without what the build writes.
fn inputs() -> Temp {
    let dir = Temp::new();
    copy_settled(&dir, |file| {
        let built = file.ends_with("society.json") || file.ends_with("notables.json");
        file.ends_with("world.json") || file.starts_with("society") && !built
    });
    dir
}

fn open(society: &std::path::Path) -> World {
    World::with_source(SharedSource::open(settled()).unwrap(), society).unwrap()
}

#[test]
fn missing_files_and_unknown_ids_are_errors() {
    let dir = inputs();
    let society = dir.join("society");
    let world = open(&society);
    assert!(matches!(
        world.plan(u64::MAX),
        Err(PeopleError::UnknownSettlement(_))
    ));
    // A settlement no plan could be drawn for needs society's buildings.
    let mix = stored()
        .settlements
        .into_iter()
        .find(|s| s.buildings == "mix");
    let id = mix.unwrap().settlement_id.get();
    assert!(world.slots(id).unwrap().is_empty());
    let message = world.buildings(id).unwrap_err().to_string();
    assert!(message.contains("tektomancer society build"), "{message}");

    let files = SocietyFiles::read(&society).unwrap();
    let realms = &files.realms.as_ref().unwrap().realms;
    assert!(realms.iter().all(|r| files.realm(r.id).unwrap().id == r.id));
    std::fs::remove_file(society.join("realms.json")).unwrap();
    let files = SocietyFiles::read(&society).unwrap();
    assert!(files.realms.is_none() && files.realm(1).is_none());
    std::fs::write(society.join("realms.json"), "{").unwrap();
    assert!(matches!(
        SocietyFiles::read(&society),
        Err(PeopleError::Format { .. })
    ));
    std::fs::remove_file(society.join("roads.json")).unwrap();
    assert!(matches!(
        SocietyFiles::read(&society),
        Err(PeopleError::Io { .. })
    ));
}

#[test]
fn a_redrawn_plan_is_checked_against_stored_notables() {
    let dir = inputs();
    let society = dir.join("society");
    tektomancer_society::output::write_json(&simulated(), &society.join("society.json")).unwrap();
    let files = society_files();
    // Two planned hamlets; the first one's stored fingerprint is another
    // plan's.
    let mut notables = stored();
    let mut hamlets = notables.settlements.iter_mut().filter(|s| {
        let (x, _) = files.settlement(s.settlement_id.get()).unwrap();
        s.buildings == "plan"
            && !s.npcs.is_empty()
            && x.tier == tektomancer_settle::model::Tier::Hamlet
    });
    let first = hamlets.next().unwrap();
    first.plan_fingerprint = Some("0".repeat(32));
    let a = first.settlement_id.get();
    let b = hamlets.next().unwrap().settlement_id.get();
    written(&notables, &society);
    let world = open(&society);
    world.plan(b).unwrap();
    assert!(!world.try_notables_of(b).unwrap().is_empty());
    world.plan(a).unwrap();
    assert!(matches!(
        world.try_notables_of(a),
        Err(PeopleError::Stale(_))
    ));
    assert!(world.notables_of(a).is_empty());
}

#[test]
fn commoner_lookups_reuse_one_skeleton_per_settlement() {
    let world = World::open(settled()).unwrap();
    let planned = stored()
        .settlements
        .into_iter()
        .find(|s| s.buildings == "plan");
    let id = planned.unwrap().settlement_id.get();
    let first = world.generator(id).unwrap();
    assert!(std::sync::Arc::ptr_eq(
        &first,
        &world.generator(id).unwrap()
    ));
    // The cached generator expands the same people as a fresh one.
    let profile = world.profile(id).unwrap();
    let (buildings, _) = world.buildings(id).unwrap();
    let slots = world.slots(id).unwrap();
    let fresh =
        tektomancer_npc::Generator::with_notables(world.seed(), &profile, &buildings, &slots);
    let fresh = fresh.unwrap();
    for npc in fresh.ids().take(25) {
        assert_eq!(first.npc(npc).unwrap(), fresh.npc(npc).unwrap());
    }
}
