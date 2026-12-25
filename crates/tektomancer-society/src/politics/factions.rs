//! Factions within a settlement: court, guilds, clergy, watch, criminals and
//! the rest, each with goals, a leader slot, a seat building and stances
//! towards the others (symmetric, one record per unordered pair).

use crate::buildings::first_of;
use crate::ctx::Ctx;
use crate::economy::EconomyRun;
use crate::history::{EventKind, History};
use crate::input::{Function, Tier};
use crate::num::{i64_of, u8_of};
use crate::rng::Stream;
use crate::roles::{head_kind, role_id};
use crate::tables::{entries, FactionKind};
use crate::text::{pick_fill, Slots};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// One faction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Faction {
    /// Stable id (`f<settlement>.<kind>`).
    pub id: String,
    /// Settlement.
    #[serde(with = "tektomancer_ids::u64_str")]
    #[cfg_attr(feature = "schema", schemars(with = "String"))]
    pub settlement: u64,
    /// Kind key.
    pub kind: String,
    /// Readable kind.
    pub kind_label: String,
    /// Name.
    pub name: String,
    /// What it wants.
    pub goals: Vec<String>,
    /// Leader NPC slot.
    pub leader_role: String,
    /// Building it meets in.
    pub seat_building: Option<u64>,
    /// Influence, 0–100.
    pub influence: u8,
}

/// How two factions stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum FactionStance {
    /// Working together.
    Allied,
    /// On good terms.
    Friendly,
    /// Competing.
    Rival,
    /// Openly hostile.
    Hostile,
}

impl FactionStance {
    /// Key used in `factions.json` reasons.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Allied => "allied",
            Self::Friendly => "friendly",
            Self::Rival => "rival",
            Self::Hostile => "hostile",
        }
    }
}

/// Stance between factions `a < b` (by id) of one settlement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FactionRelation {
    /// Lower faction id.
    pub a: String,
    /// Higher faction id.
    pub b: String,
    /// Stance.
    pub stance: FactionStance,
    /// Why.
    pub reason: String,
}

/// Context a settlement's factions depend on.
#[derive(Debug, Clone)]
pub struct Local<'h> {
    /// House of the local lord or ruler, if any.
    pub lord_house: Option<String>,
    /// Realm levy on trade, percent.
    pub tax_pct: u32,
    /// History.
    pub history: &'h History,
    /// Lookups over `history`.
    pub index: &'h crate::history::index::HistoryIndex,
}

/// Factions and their relations for node `i`.
#[must_use]
pub fn factions(
    ctx: &Ctx<'_>,
    i: usize,
    econ: &EconomyRun,
    local: &Local<'_>,
    used_names: &mut BTreeSet<String>,
) -> (Vec<Faction>, Vec<FactionRelation>) {
    let s = ctx.s(i);
    let mut rng = Stream::new(ctx.seed, "factions", s.id, 0);
    let town = Town::new(ctx, i, econ, local, &mut rng);
    let mut out = Vec::new();
    for k in ctx.t.factions.kinds.iter().filter(|k| town.hosts(k)) {
        let influence = i64::from(k.power) + rng.range(-5, 5) + town.boost(&k.key);
        let goals = town.goals(k, &mut rng);
        let name = crate::text::pick_name(&k.names, &mut rng, &town.slots);
        out.push(Faction {
            id: format!("f{}.{}", s.id, k.key),
            settlement: s.id,
            kind: k.key.clone(),
            kind_label: k.label.clone(),
            name: unique(name, &s.name, used_names),
            goals,
            leader_role: role_id(s.id, town.leader(k)),
            seat_building: first_of(ctx.buildings_of(i), &k.seat).map(|b| b.id),
            influence: u8_of(influence.clamp(5, 95)),
        });
    }
    let mut relations = Vec::new();
    for (x, fa) in out.iter().enumerate() {
        for fb in &out[x + 1..] {
            relations.extend(town.relation(fa, fb, &mut rng));
        }
    }
    (out, relations)
}

/// What a settlement's factions and their quarrels turn on.
struct Town<'a> {
    ctx: &'a Ctx<'a>,
    i: usize,
    econ: &'a EconomyRun,
    tax_pct: u32,
    /// Plague, famine or flood within living memory.
    recent_woe: bool,
    /// Whether it has changed realms.
    captured: bool,
    /// The slots its goals and names use.
    slots: Slots,
}

impl<'a> Town<'a> {
    fn new(
        ctx: &'a Ctx<'a>,
        i: usize,
        econ: &'a EconomyRun,
        local: &Local<'_>,
        rng: &mut Stream,
    ) -> Self {
        let s = ctx.s(i);
        let top_good = econ.per_node[i]
            .ledger
            .exports
            .iter()
            .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
            .map_or("grain", |(k, _)| k.as_str());
        let good = ctx.t.good_label(top_good);
        let craft = ctx
            .buildings_of(i)
            .iter()
            .find_map(|b| b.craft().map(str::to_string))
            .unwrap_or_else(|| "weaver".to_string());
        let house = local.lord_house.clone().unwrap_or_else(|| s.name.clone());
        let patron = rng.pick(&ctx.t.factions.patrons).cloned();
        let recent_woe = local.index.events_of(local.history, s.id).any(|e| {
            matches!(
                e.kind,
                EventKind::Plague | EventKind::Famine | EventKind::Flood
            ) && ctx.present - e.year < 40
        });
        Self {
            ctx,
            i,
            econ,
            tax_pct: local.tax_pct,
            recent_woe,
            captured: local.index.first_shift(local.history, s.id).is_some(),
            slots: Slots::new()
                .with("settlement", s.name.clone())
                .with("house", house)
                .with("good", good.to_string())
                .with("good_title", crate::text::title_case(good))
                .with("craft", craft)
                .with("patron", patron.unwrap_or_default()),
        }
    }

    /// Whether a faction of kind `k` forms here.
    fn hosts(&self, k: &FactionKind) -> bool {
        let s = self.ctx.s(self.i);
        let blds = self.ctx.buildings_of(self.i);
        let open = k.buildings_any.is_empty() && k.functions_any.is_empty();
        let by_building = || {
            k.buildings_any
                .iter()
                .any(|b| blds.iter().any(|x| &x.function == b))
        };
        let by_function = || {
            k.functions_any
                .iter()
                .any(|f| s.functions.iter().any(|x| x.key() == f))
        };
        s.tier >= k.min_tier && (open || by_building() || by_function())
    }

    /// The role that leads a faction of kind `k` here.
    fn leader<'k>(&self, k: &'k FactionKind) -> &'k str {
        let leader = match (self.ctx.s(self.i).tier, k.leader_hamlet.as_deref()) {
            (Tier::Hamlet, Some(small)) => small,
            _ => k.leader.as_str(),
        };
        if leader == "head" {
            head_kind(self.ctx, self.i)
        } else {
            leader
        }
    }

    /// Influence a kind of faction gains from what the settlement is.
    fn boost(&self, kind: &str) -> i64 {
        let s = self.ctx.s(self.i);
        match kind {
            "merchants" => {
                let goods = &self.econ.per_node[self.i].key_goods;
                i64_of(goods.iter().map(|g| g.value_sp).sum::<u64>() / 5000).min(20)
            }
            "temple" if self.recent_woe => 12,
            "criminals" if s.wealth < 120 || s.has(Function::Port) => 10,
            "watch" if s.has(Function::Fortress) => 10,
            "court" if self.ctx.is_seat(self.i) => 15,
            _ => 0,
        }
    }

    /// Two different goals of a faction of kind `k`, if it has as many.
    fn goals(&self, k: &FactionKind, rng: &mut Stream) -> Vec<String> {
        let rural = !self.ctx.s(self.i).tier.is_urban() && !k.goals_rural.is_empty();
        let mut pool = if rural { &k.goals_rural } else { &k.goals }.clone();
        let mut goals = Vec::new();
        for _ in 0..2 {
            if pool.is_empty() {
                break;
            }
            let at = crate::num::usize_of(rng.below(crate::num::u64_of_usize(pool.len())));
            goals.push(self.slots.fill(&pool.remove(at)));
        }
        goals
    }

    /// How two factions stand and why; `None` when they are indifferent.
    fn relation(&self, fa: &Faction, fb: &Faction, rng: &mut Stream) -> Option<FactionRelation> {
        let t = &self.ctx.t.factions;
        let pair =
            |p: &str, q: &str| (fa.kind == p && fb.kind == q) || (fa.kind == q && fb.kind == p);
        let base = t
            .affinity
            .iter()
            .find(|a| pair(&a.0, &a.1))
            .map_or(0, |a| a.2);
        let taxed = self.tax_pct >= 12;
        let mut v = base;
        if pair("merchants", "court") && taxed {
            v -= 1;
        }
        if self.captured && (pair("court", "commons") || pair("court", "merchants")) {
            v -= 1;
        }
        if pair("court", "commons") && (self.recent_woe || taxed || self.captured) {
            v -= 1;
        }
        if self.recent_woe && pair("temple", "commons") {
            v += 1;
        }
        if rng.chance(150) {
            v += if rng.chance(500) { 1 } else { -1 };
        }
        let stance = match v {
            i32::MIN..=-2 => FactionStance::Hostile,
            -1 => FactionStance::Rival,
            0 => return None,
            1 => FactionStance::Friendly,
            _ => FactionStance::Allied,
        };
        // Pair reasons name the alphabetically first kind `{a}`.
        let (first, second) = if fa.kind <= fb.kind {
            (fa, fb)
        } else {
            (fb, fa)
        };
        let sl = self
            .slots
            .clone()
            .with("a", first.name.clone())
            .with("b", second.name.clone());
        let specific = t
            .pair_reasons
            .get(&format!("{}|{}", first.kind, second.kind))
            .filter(|_| base != 0 && (base < 0) == (v < 0));
        let generic = entries(&t.reasons, stance.key());
        let reason = pick_fill(specific.map_or(generic, Vec::as_slice), rng, &sl);
        let (a, b) = if fa.id < fb.id { (fa, fb) } else { (fb, fa) };
        Some(FactionRelation {
            a: a.id.clone(),
            b: b.id.clone(),
            stance,
            reason,
        })
    }
}

/// `name`, or `name of <settlement>` when another faction already has it.
fn unique(name: String, settlement: &str, used: &mut BTreeSet<String>) -> String {
    let name = if used.contains(&name) {
        format!("{name} of {settlement}")
    } else {
        name
    };
    used.insert(name.clone());
    name
}
