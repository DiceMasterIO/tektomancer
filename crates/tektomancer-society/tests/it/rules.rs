//! What holds of every society: goods add up, time runs forwards, the past
//! ends in the given present, and every reference resolves.

use crate::{Built, BUILT};
use std::collections::{BTreeMap, BTreeSet};
use tektomancer_society::families::lint;
use tektomancer_society::history::{Event, CAUSE_KINDS};
use tektomancer_society::hooks::{MAX_HOOKS, MIN_HOOKS};
use tektomancer_society::politics::relations::{relation, Stance};
use tektomancer_society::refs::EntityRef;
use tektomancer_society::tables::Tables;
use tektomancer_society::{simulate_society, Society};

fn four() -> &'static [Built] {
    &BUILT[..4]
}

#[test]
fn every_load_is_produced_used_or_traded() {
    for Built {
        seed, society: s, ..
    } in four()
    {
        for g in &s.economy.goods {
            let k = g.good.as_str();
            let get = |b: &BTreeMap<String, u64>| b.get(k).copied().unwrap_or(0);
            let (mut exports, mut imports) = (0, 0);
            for st in &s.settlements {
                let l = &st.economy.ledger;
                let used = get(&l.local_use);
                let supply = used + get(&l.exports) + get(&l.stored);
                let demand = used + get(&l.imports) + get(&l.shortfall);
                assert_eq!(
                    (get(&l.production), get(&l.demand)),
                    (supply, demand),
                    "{k} at {} of seed {seed}",
                    st.name
                );
                exports += get(&l.exports);
                imports += get(&l.imports);
            }
            let flows = s.economy.flows.iter().filter(|f| f.good == k);
            let flowed: u64 = flows.map(|f| f.amount).sum();
            assert_eq!((imports, flowed), (exports, exports), "{k}");
            assert_eq!(g.produced, g.local_use + g.traded + g.stored, "{k}");
        }
    }
}

#[test]
fn goods_flow_along_roads_within_their_range() {
    let tables = Tables::load().unwrap();
    for Built {
        world, society: s, ..
    } in four()
    {
        let ends: BTreeMap<u64, _> = world.roads.iter().map(|r| (r.id, (r.from, r.to))).collect();
        for f in &s.economy.flows {
            assert!(f.amount > 0 && f.from != f.to);
            assert_eq!(
                (f.path.first(), f.path.last()),
                (Some(&f.from), Some(&f.to))
            );
            assert_eq!(f.roads.len() + 1, f.path.len());
            for (hop, r) in f.path.windows(2).zip(&f.roads) {
                let (a, b) = ends[r];
                let b = b.unwrap();
                assert!(hop == [a, b] || hop == [b, a], "road {r}");
            }
            let range = u64::from(tables.good(&f.good).unwrap().range_km) * 1000;
            assert!(f.distance_m <= range, "{}", f.good);
        }
    }
}

#[test]
fn nothing_happens_before_its_cause_or_founding() {
    for Built {
        seed, society: s, ..
    } in four()
    {
        let h = &s.history;
        assert!((200..=500).contains(&h.present_year), "seed {seed}");
        let founded: BTreeMap<u64, i32> = s.settlements.iter().map(|x| (x.id, x.founded)).collect();
        let mut last = (i32::MIN, 0);
        for e in &h.events {
            assert!((1..=h.present_year).contains(&e.year) && (e.year, e.id) > last);
            last = (e.year, e.id);
            assert!(
                e.settlements.iter().all(|id| founded[id] <= e.year),
                "{}",
                e.title
            );
            assert!(e.end_year.is_none_or(|end| end >= e.year), "{}", e.title);
        }
        for st in &s.settlements {
            assert!(st.founded_from.is_none_or(|p| founded[&p] <= st.founded));
            let samples = &st.prosperity.samples;
            assert_eq!(samples[0][0], st.founded);
            assert_eq!(samples[samples.len() - 1][0], h.present_year);
        }
        assert!(!h.ruins.is_empty());
        for r in &h.ruins {
            assert!(r.founded < r.abandoned && r.abandoned < h.present_year);
            let cause = r.cause_event.and_then(|c| h.event(c));
            assert!(cause.is_none_or(|e| e.year > r.founded && e.year <= r.abandoned));
        }
    }
}

#[test]
fn causes_come_first_and_touch_their_effects() {
    for Built {
        world, society: s, ..
    } in BUILT.iter()
    {
        let h = &s.history;
        let mut names = BTreeSet::new();
        for e in &h.events {
            assert!(
                e.name.as_ref().is_none_or(|n| names.insert(n)),
                "{}",
                e.title
            );
            let kind = e.cause_kind.as_deref();
            assert!(kind.is_none_or(|k| CAUSE_KINDS.contains(&k)), "{}", e.title);
            let Some(c) = e.cause else { continue };
            let cause = h.event(c).unwrap();
            let by_road = |a: &Event, b: &Event| {
                world.roads.iter().any(|r| {
                    let to = r.to.unwrap_or(0);
                    a.settlements.contains(&r.from) && b.settlements.contains(&to)
                        || b.settlements.contains(&r.from) && a.settlements.contains(&to)
                })
            };
            let connected = e.realms.iter().any(|r| cause.realms.contains(r))
                || e.settlements.iter().any(|x| cause.settlements.contains(x))
                || by_road(e, cause)
                || e.refs.contains(&EntityRef::Event { id: c });
            assert!(cause.year <= e.year && connected, "{}", e.title);
        }
    }
}

#[test]
fn history_ends_in_the_given_realms_and_seats() {
    for Built {
        world, society: s, ..
    } in four()
    {
        let h = &s.history;
        let replayed = h.replay_partition().unwrap();
        for w in &world.settlements {
            assert_eq!(replayed[&w.id], w.realm_id, "{}", w.name);
        }
        for r in &world.realms {
            let state = &s.realms.iter().find(|x| x.state.id == r.id).unwrap().state;
            let mine = world.settlements.iter().filter(|x| x.realm_id == r.id);
            let mut members = state.members.clone();
            members.sort_unstable();
            assert_eq!(
                (state.seat, members),
                (r.seat, mine.map(|x| x.id).collect())
            );
            assert!(h.border_shifts.iter().all(|b| b.settlement != r.seat));
            // Reigns run from the realm's founding to today without gaps.
            let reigns: Vec<_> = h.reigns.iter().filter(|x| x.realm_id == r.id).collect();
            assert_eq!(reigns[0].from, state.founded);
            assert!(reigns.windows(2).all(|p| p[0].to == Some(p[1].from)));
            let last = reigns[reigns.len() - 1];
            assert_eq!((&last.to, &last.regnal), (&None, &state.ruler.regnal));
            assert!(h
                .dynasties
                .iter()
                .any(|d| d.id == last.dynasty_id && d.to.is_none()));
        }
        for b in &h.border_shifts {
            let war = h.wars.iter().find(|w| w.event == b.war_event).unwrap();
            assert_eq!((war.to, war.winner), (Some(b.year), Some(b.to_realm)));
        }
    }
}

#[test]
fn wars_and_treaties_agree_both_ways() {
    for Built { society: s, .. } in four() {
        let ids: Vec<u64> = s.realms.iter().map(|r| r.state.id).collect();
        assert_eq!(s.relations.len(), ids.len() * (ids.len() - 1) / 2);
        let pairs: BTreeSet<_> = s.relations.iter().map(|r| (r.a, r.b)).collect();
        assert_eq!(pairs.len(), s.relations.len());
        for r in &s.relations {
            assert!(r.a < r.b);
            let found = relation(&s.relations, r.a, r.b);
            assert_eq!(
                (found, relation(&s.relations, r.b, r.a)),
                (Some(r), Some(r))
            );
            let mut wars = s.history.wars.iter();
            let ongoing = wars.any(|w| w.to.is_none() && w.realms == [r.a, r.b]);
            assert_eq!(r.stance == Stance::War, ongoing);
        }
        for st in &s.settlements {
            let ids: BTreeSet<&str> = st.factions.iter().map(|f| f.id.as_str()).collect();
            let mut seen = BTreeSet::new();
            for r in &st.faction_relations {
                let known = ids.contains(r.a.as_str()) && ids.contains(r.b.as_str());
                assert!(
                    r.a < r.b && known && seen.insert((&r.a, &r.b)),
                    "{}",
                    st.name
                );
            }
        }
    }
}

/// Every reference a record makes, with the id it must find.
fn references(s: &Society) -> Vec<EntityRef> {
    let event = |id| EntityRef::Event { id };
    let dynasty = |id: &String| EntityRef::Dynasty { id: id.clone() };
    let mut v = Vec::new();
    for st in &s.settlements {
        let building = |id| EntityRef::Building {
            settlement: st.id,
            id,
        };
        v.extend(st.hooks.iter().flat_map(|h| h.refs.clone()));
        v.extend(st.history_hooks.iter().flat_map(|h| h.refs.clone()));
        v.push(event(st.founding_event));
        for f in &st.factions {
            v.push(EntityRef::role(&f.leader_role));
            v.extend(f.seat_building.map(building));
        }
        for r in &st.roles {
            v.extend(r.building.map(building));
            v.extend(r.faction.as_deref().map(EntityRef::faction));
        }
    }
    for r in &s.realms {
        v.extend(r.hooks.iter().flat_map(|h| h.refs.clone()));
        v.push(EntityRef::role(&r.state.ruler.role));
        v.push(dynasty(&r.state.ruler.dynasty));
        v.push(EntityRef::settlement(r.state.seat));
        v.extend(r.state.members.iter().map(|&m| EntityRef::settlement(m)));
        for x in &r.state.vassals {
            v.push(EntityRef::role(&x.role));
            v.push(EntityRef::settlement(x.settlement));
        }
    }
    for e in &s.history.events {
        v.extend(e.refs.clone());
        v.extend(e.settlements.iter().map(|&i| EntityRef::settlement(i)));
        v.extend(e.realms.iter().map(|&i| EntityRef::realm(i)));
        v.extend(e.cause.map(event));
    }
    v.extend(s.history.wars.iter().map(|w| event(w.event)));
    for r in &s.history.ruins {
        v.extend([event(r.event), EntityRef::settlement(r.near)]);
        v.extend(r.cause_event.map(event));
    }
    v.extend(s.history.reigns.iter().map(|x| dynasty(&x.dynasty_id)));
    for r in &s.relations {
        v.extend(r.wars.iter().map(|&id| event(id)));
        v.extend(r.border_roads.iter().map(|&id| EntityRef::road(id)));
    }
    v
}

#[test]
fn every_reference_resolves() {
    for Built {
        world, society: s, ..
    } in four()
    {
        let towns = || s.settlements.iter();
        for r in references(s) {
            let found = match &r {
                EntityRef::Settlement { id } => towns().any(|x| x.id == *id),
                EntityRef::Realm { id } => s.realms.iter().any(|x| x.state.id == *id),
                EntityRef::Road { id } => world.roads.iter().any(|x| x.id == *id),
                EntityRef::Building { settlement, id } => {
                    towns().any(|x| x.id == *settlement && x.buildings.iter().any(|b| b.id == *id))
                }
                EntityRef::Faction { id } => {
                    towns().any(|x| x.factions.iter().any(|f| f.id == *id))
                }
                EntityRef::Role { id } => towns().any(|x| x.roles.iter().any(|f| f.id == *id)),
                EntityRef::Ruin { id } => s.history.ruins.iter().any(|x| x.id == *id),
                EntityRef::Event { id } => s.history.events.iter().any(|x| x.id == *id),
                EntityRef::Dynasty { id } => s.history.dynasties.iter().any(|x| x.id == *id),
                EntityRef::Good { key } => s.economy.goods.iter().any(|g| g.good == *key),
            };
            assert!(found, "{r:?}");
        }
        for r in &s.realms {
            let slot = |settlement, role: &str| {
                let st = towns().find(|x| x.id == settlement).unwrap();
                st.roles.iter().find(|x| x.id == role).unwrap()
            };
            let ruler = slot(r.state.seat, &r.state.ruler.role);
            assert_eq!(ruler.kind, "ruler");
            assert_eq!(ruler.family_name.as_ref(), Some(&r.state.ruler.house));
            for v in &r.state.vassals {
                let vassal = slot(v.settlement, &v.role);
                assert_eq!(vassal.given_name.as_ref(), Some(&v.given));
            }
        }
    }
}

fn strings(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::String(s) => out.push(s.clone()),
        serde_json::Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        serde_json::Value::Object(m) => m.values().for_each(|x| strings(x, out)),
        _ => {}
    }
}

#[test]
fn hooks_are_counted_and_no_slot_stays_unfilled() {
    for Built {
        seed, society: s, ..
    } in BUILT.iter()
    {
        let mut ids = BTreeSet::new();
        let realm_hooks = s.realms.iter().map(|r| &r.hooks);
        for hooks in s.settlements.iter().map(|x| &x.hooks).chain(realm_hooks) {
            assert!(
                (MIN_HOOKS..=MAX_HOOKS).contains(&hooks.len()),
                "seed {seed}"
            );
            assert!(hooks
                .iter()
                .all(|h| ids.insert(&h.id) && !h.refs.is_empty()));
        }
        let lines = |n| (2..=4).contains(&n);
        assert!(s.settlements.iter().all(|x| lines(x.history_hooks.len())));
        let mut text = Vec::new();
        strings(&serde_json::to_value(s).unwrap(), &mut text);
        let open = text.iter().find(|t| t.contains(['{', '}']));
        assert_eq!(open, None, "seed {seed}");
    }
}

/// Stat blocks and classes are SRD 5.1; role ids depend only on the world.
#[test]
fn roles_use_srd_stats_and_stable_ids() {
    const BLOCKS: &str = "acolyte|bandit|bandit captain|berserker|commoner|cult fanatic|cultist|\
        druid|gladiator|guard|knight|mage|noble|priest|scout|spy|thug|tribal warrior|veteran|\
        archmage|assassin";
    const CLASSES: &str =
        "barbarian|bard|cleric|druid|fighter|monk|paladin|ranger|rogue|sorcerer|warlock|wizard";
    let listed = |list: &str, x: &str| list.split('|').any(|y| y == x);
    for Built { society: s, .. } in four() {
        for st in &s.settlements {
            let mut ids = BTreeSet::new();
            for r in &st.roles {
                assert!(ids.insert(&r.id) && r.id.starts_with(&format!("r{}.", st.id)));
                assert!(r.stat_block.is_some() || r.class.is_some(), "{}", r.id);
                assert!(r.stat_block.as_ref().is_none_or(|b| listed(BLOCKS, b)));
                let class = r.class.as_ref();
                assert!(class.is_none_or(|c| listed(CLASSES, &c.class) && c.level <= 20));
                assert!(r.building.is_some(), "{}", r.id);
            }
            let has = |k: &str| st.buildings.iter().any(|b| b.function == k);
            let role = |k: &str| st.roles.iter().any(|r| r.kind == k);
            assert!(["ruler", "lord", "reeve", "elder"].into_iter().any(role));
            let armed = has("barracks") || has("guardhouse") || has("keep");
            assert_eq!(
                (has("temple"), armed),
                (role("high_priest"), role("captain"))
            );
        }
    }
    let first = &BUILT[1];
    let other = simulate_society(4242, &first.world).unwrap();
    let ids = |s: &Society| -> BTreeSet<String> {
        let roles = s.settlements.iter().flat_map(|x| &x.roles);
        roles.map(|r| r.id.clone()).collect()
    };
    assert_eq!(ids(&first.society), ids(&other));
}

#[test]
fn template_linter_rejects_bad_tables() {
    let t = Tables::load().unwrap();
    assert!(lint(&t.history).is_ok());
    let mut unknown = t.history.clone();
    unknown.events.get_mut("flood").unwrap()[0] = "{nonsense} floods".into();
    let mut empty = t.history.clone();
    empty.lore.get_mut("quiet").unwrap().clear();
    let mut unused = t.history.clone();
    unused.events.insert("unused_kind".into(), vec!["x".into()]);
    for bad in [unknown, empty, unused] {
        assert!(lint(&bad).is_err());
    }
}
