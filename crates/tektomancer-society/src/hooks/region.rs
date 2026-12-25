//! Realm-level tensions: wars, rivalries, succession, vassal unrest,
//! blockades of border roads, pacts, returning plague, lost ruins and tax.

use super::{select, Candidate, Hook, HookWorld};
use crate::ctx::Ctx;
use crate::history::EventKind;
use crate::num::i64_of;
use crate::politics::realm::RealmState;
use crate::politics::relations::{blockader, Stance};
use crate::refs::EntityRef;
use crate::text::Slots;

/// Hooks for realm index `ri`.
#[must_use]
pub fn hooks(ctx: &Ctx<'_>, w: &HookWorld<'_>, ri: usize) -> Vec<Hook> {
    let r = &ctx.realms[ri];
    let state = &w.realms[ri];
    let seat = ctx.s(r.seat);
    let realm = Realm {
        ctx,
        w,
        id: r.id,
        state,
        me: EntityRef::realm(r.id),
        ruler: EntityRef::role(&state.ruler.role),
        base: Slots::new()
            .with("realm", state.name.clone())
            .with("style", state.style.clone())
            .with("seat", seat.name.clone())
            .with("ruler", state.ruler.styled())
            .with("house", state.ruler.house.clone()),
    };
    let mut c = realm.neighbours();
    c.extend(realm.succession());
    c.extend(realm.vassal_unrest());
    c.extend(realm.returning_plague());
    c.extend(realm.lost_ruin());
    c.extend(realm.heavy_tax());
    c.extend(realm.court(EntityRef::settlement(seat.id)));
    select(ctx, &format!("hr{}", r.id), r.id | 1 << 40, c)
}

/// The realm whose tensions are drawn up.
struct Realm<'a> {
    ctx: &'a Ctx<'a>,
    w: &'a HookWorld<'a>,
    id: u64,
    state: &'a RealmState,
    me: EntityRef,
    ruler: EntityRef,
    /// The slots every hook of the realm can use.
    base: Slots,
}

impl Realm<'_> {
    /// One hook per neighbour, by where the two realms stand.
    fn neighbours(&self) -> Vec<Candidate> {
        let (ctx, w) = (self.ctx, self.w);
        let mut c = Vec::new();
        for rel in w.relations_of(self.id) {
            let other_id = if rel.a == self.id { rel.b } else { rel.a };
            let Some(oi) = ctx.realm_ix(other_id) else {
                continue;
            };
            let other = &w.realms[oi];
            let sl = self
                .base
                .clone()
                .with("other", other.name.clone())
                .with("other_ruler", other.ruler.styled());
            let mut refs = vec![
                self.me.clone(),
                EntityRef::realm(other_id),
                self.ruler.clone(),
                EntityRef::role(&other.ruler.role),
            ];
            let busiest = rel
                .border_roads
                .iter()
                .copied()
                .max_by_key(|&id| (w.traffic(id), std::cmp::Reverse(id)));
            refs.extend(busiest.map(EntityRef::road));
            c.push(match rel.stance {
                Stance::War => {
                    refs.extend(rel.wars.last().map(|&id| EntityRef::Event { id }));
                    Candidate::new(95, "war_front", sl, refs)
                }
                Stance::Rivalry => {
                    let trades = busiest.is_some_and(|id| w.traffic(id) > 0);
                    // One side of a pair is the blockader, the same for both.
                    let kind = match (trades, blockader(ctx.seed, rel) == self.id) {
                        (true, true) => "trade_war",
                        (true, false) => "realm_blockade",
                        _ => "rival_realm",
                    };
                    Candidate::new(70, kind, sl, refs)
                }
                Stance::Alliance | Stance::TradePact => {
                    let pact = rel.stance.label();
                    let sl = sl
                        .with("pact", pact)
                        .with("pact_title", crate::text::title_case(pact));
                    Candidate::new(44, "envoy", sl, refs)
                }
                Stance::Neutral => Candidate::new(30, "courtship", sl, refs),
            });
        }
        c
    }

    /// An old reign, or a house that could claim the throne.
    fn succession(&self) -> Option<Candidate> {
        let ruler = &self.state.ruler;
        let years = self.ctx.present - ruler.since;
        let claimant = self
            .state
            .vassals
            .iter()
            .find(|v| v.claimant && v.house != ruler.house);
        if years < 20 && claimant.is_none() {
            return None;
        }
        let mut refs = vec![
            self.me.clone(),
            self.ruler.clone(),
            EntityRef::Dynasty {
                id: ruler.dynasty.clone(),
            },
        ];
        let mut sl = self.base.clone().with("years", years.to_string());
        if let Some(v) = claimant {
            refs.push(EntityRef::role(&v.role));
            refs.push(EntityRef::settlement(v.settlement));
            sl.set(
                "claimant",
                format!("{} {} of House {}", v.title, v.given, v.house),
            );
        } else {
            sl.set("claimant", "a cousin nobody has seen in years".to_string());
        }
        let kind = if years >= 20 {
            "succession"
        } else {
            "claimant"
        };
        let weight = 58 + i64::from(claimant.is_some()) * 10;
        Some(Candidate::new(weight, kind, sl, refs))
    }

    /// The least loyal vassal, when disloyal enough to rise.
    fn vassal_unrest(&self) -> Option<Candidate> {
        let v = self
            .state
            .vassals
            .iter()
            .min_by_key(|v| (v.loyalty, v.settlement))
            .filter(|v| v.loyalty < 50)?;
        let name = self.ctx.name_of(v.settlement);
        let grievance = v.grievances.first().cloned();
        let sl = self
            .base
            .clone()
            .with("vassal", format!("{} {} of {}", v.title, v.given, name))
            .with(
                "grievance",
                grievance.unwrap_or_else(|| "old slights".to_string()),
            );
        let refs = vec![
            self.me.clone(),
            self.ruler.clone(),
            EntityRef::role(&v.role),
            EntityRef::settlement(v.settlement),
        ];
        let weight = 60 + i64::from(50 - v.loyalty);
        Some(Candidate::new(weight, "vassal_revolt", sl, refs))
    }

    /// The last plague, which may return.
    fn returning_plague(&self) -> Option<Candidate> {
        let e = self
            .w
            .index
            .realm_events(self.w.history, self.id)
            .filter(|e| e.kind == EventKind::Plague)
            .max_by_key(|e| (e.year, e.id))?;
        let years = self.ctx.present - e.year;
        let sl = self
            .base
            .clone()
            .with("plague", crate::text::event_phrase(e))
            .with("years", years.to_string());
        let mut refs = vec![self.me.clone(), EntityRef::Event { id: e.id }];
        let struck = e.settlements.iter().take(2);
        refs.extend(struck.map(|&id| EntityRef::settlement(id)));
        let weight = 30 + (30 - i64::from(years) / 3).max(0);
        Some(Candidate::new(weight, "plague_return", sl, refs))
    }

    /// The realm's oldest ruin.
    fn lost_ruin(&self) -> Option<Candidate> {
        let ruins = self.w.history.ruins.iter();
        let ruin = ruins
            .filter(|x| x.realm_id == self.id)
            .min_by_key(|x| (x.founded, x.id))?;
        let sl = self
            .base
            .clone()
            .with("ruin", ruin.name.clone())
            .with("kind", ruin.kind.clone())
            .with("near", self.ctx.name_of(ruin.near))
            .with("year", ruin.founded.to_string());
        let refs = vec![
            self.me.clone(),
            EntityRef::Ruin { id: ruin.id },
            EntityRef::settlement(ruin.near),
        ];
        Some(Candidate::new(42, "lost_ruin", sl, refs))
    }

    /// A tax high enough to be refused.
    fn heavy_tax(&self) -> Option<Candidate> {
        let st = self.state;
        if st.tax_pct < 14 {
            return None;
        }
        let sl = self
            .base
            .clone()
            .with("tax", st.tax_pct.to_string())
            .with("levy", st.levy_sp.to_string());
        let weight = 34 + i64_of(u64::from(st.tax_pct));
        let refs = vec![self.me.clone(), self.ruler.clone()];
        Some(Candidate::new(weight, "tax_revolt", sl, refs))
    }

    /// What a court at `seat` does in quiet years.
    fn court(&self, seat: EntityRef) -> [Candidate; 3] {
        let (me, ruler) = (&self.me, &self.ruler);
        let all = vec![me.clone(), ruler.clone(), seat.clone()];
        [
            (12, "royal_progress", all.clone()),
            (11, "census", vec![me.clone(), seat]),
            (10, "tourney", all),
        ]
        .map(|(weight, kind, refs)| Candidate::new(weight, kind, self.base.clone(), refs))
    }
}
