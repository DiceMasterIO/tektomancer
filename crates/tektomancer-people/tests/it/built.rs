//! `tektomancer society build`: the two files it writes and what must hold of them.

use crate::temp::Temp;
use crate::{copy_settled, golden, society_files};
use std::collections::BTreeMap;
use tektomancer_npc::ranks::{job_rank, lifestyle_band, office_rank};
use tektomancer_npc::Tier;

fn key<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn build_writes_pinned_society_and_notables() {
    let dir = Temp::new();
    copy_settled(&dir, |file| {
        !file.ends_with("society.json") && !file.ends_with("notables.json")
    });
    let report = tektomancer_people::build(&dir).unwrap();
    let out = dir.join("society");
    let mut society: tektomancer_society::Society =
        tektomancer_people::files::read(&out.join("society.json")).unwrap();
    let mut notables: tektomancer_people::NotablesFile =
        tektomancer_people::files::read(&out.join("notables.json")).unwrap();

    let stored = &notables.settlements;
    let planned = stored.iter().filter(|s| s.buildings == "plan").count();
    let people: usize = stored.iter().map(|s| s.npcs.len()).sum();
    let got = (report.settlements, report.planned, report.notables);
    assert_eq!(got, (stored.len(), planned, people));
    assert!(stored
        .iter()
        .all(|s| s.plan_fingerprint.is_some() == (s.buildings == "plan")));
    plausible_mix(&society, &notables);

    // Both files carry the stamp of the settlement files they came from,
    // which names the build and so is left out of the digests.
    let files = society_files();
    let stamp = files.settlements.stamp.unwrap();
    assert_ne!(stamp.world_json, tektomancer_settle::stamp::DETACHED);
    assert_eq!(society.settle_stamp.take(), Some(stamp.id.clone()));
    assert_eq!(notables.settle_stamp.take(), Some(stamp.id));
    let society = tektomancer_society::output::to_json(&society).unwrap();
    let path = out.join("notables.json");
    notables.index.clear();
    let notables = tektomancer_people::notables::encode(&path, &notables).unwrap();
    golden::check(
        "build",
        [
            ("society.json".to_owned(), society.into_bytes()),
            ("notables.json".to_owned(), notables),
        ],
    );
}

/// Ranks follow job and office, masters are a minority, gentry are rare
/// (logic/13 §npc-ranks).
fn plausible_mix(
    society: &tektomancer_society::Society,
    notables: &tektomancer_people::NotablesFile,
) {
    let files = society_files();
    let mut ranks: BTreeMap<String, usize> = BTreeMap::new();
    let settlements = files.settlements.settlements.iter();
    for ((s, stored), soc) in settlements
        .zip(&notables.settlements)
        .zip(&society.settlements)
    {
        assert_eq!(stored.settlement_id, s.id);
        let tier: Tier = serde_json::from_value(serde_json::to_value(s.tier).unwrap()).unwrap();
        for npc in &stored.npcs {
            let office = soc.roles.iter().find(|r| r.title == npc.job.title);
            let job = job_rank(&npc.job.key, tier).unwrap();
            let office = office.and_then(|r| office_rank(&r.kind, tier).unwrap());
            assert_eq!(
                npc.social_rank,
                office.map_or(job, |o| o.max(job)),
                "{}",
                npc.job.title
            );
            let [lo, hi] = lifestyle_band(npc.social_rank).unwrap().unwrap();
            assert!(
                (lo..=hi).contains(&npc.lifestyle),
                "{} in {}",
                npc.job.title,
                s.name
            );
            *ranks.entry(key(&npc.social_rank)).or_default() += 1;
        }
    }
    let total: usize = ranks.values().sum();
    let percent = |k: &str| ranks.get(k).copied().unwrap_or(0) * 100 / total;
    assert!(
        percent("master") <= 40 && percent("tradesfolk") >= 40,
        "{ranks:?}"
    );
    assert!(percent("gentry") + percent("noble") <= 10, "{ranks:?}");
}
