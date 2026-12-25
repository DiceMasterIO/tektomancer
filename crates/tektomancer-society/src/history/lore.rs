//! History hooks: 2–4 lines of original text per settlement, each drawn
//! from something that actually happened to it in the timeline.

use super::founding::{site_phrase, Founding};
use super::index::HistoryIndex;
use super::stories::is_disaster;
use super::{EventKind, History};
use crate::ctx::Ctx;
use crate::economy::EconomyRun;
use crate::refs::EntityRef;
use crate::rng::Stream;
use crate::tables::entries;
use crate::text::{pick_fill, Slots};
use serde::{Deserialize, Serialize};

/// One line of settlement history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct HistoryHook {
    /// The line.
    pub text: String,
    /// Year it refers to, if any.
    pub year: Option<i32>,
    /// Entities it mentions.
    pub refs: Vec<EntityRef>,
}

/// What one settlement's lore reads.
struct Sources<'a> {
    f: &'a Founding,
    h: &'a History,
    ix: &'a HistoryIndex,
    econ: &'a EconomyRun,
    /// Flow indices by exporting settlement, in flow order.
    flows_from: std::collections::BTreeMap<u64, Vec<usize>>,
}

/// History hooks per node.
#[must_use]
pub fn lore(
    ctx: &Ctx<'_>,
    f: &Founding,
    h: &History,
    ix: &HistoryIndex,
    econ: &EconomyRun,
) -> Vec<Vec<HistoryHook>> {
    let mut flows_from: std::collections::BTreeMap<u64, Vec<usize>> = Default::default();
    for (k, fl) in econ.economy.flows.iter().enumerate() {
        flows_from.entry(fl.from).or_default().push(k);
    }
    let src = Sources {
        f,
        h,
        ix,
        econ,
        flows_from,
    };
    (0..ctx.n()).map(|i| one(ctx, &src, i)).collect()
}

fn one(ctx: &Ctx<'_>, src: &Sources<'_>, i: usize) -> Vec<HistoryHook> {
    let s = ctx.s(i);
    let mut page = Page {
        ctx,
        src,
        i,
        rng: Stream::new(ctx.seed, "lore", s.id, 0),
        base: Slots::new()
            .with("settlement", s.name.clone())
            .with("site", site_phrase(ctx, i))
            .with("era", ctx.t.history.era_abbrev.as_str()),
        lines: Vec::new(),
    };
    if !s.history.is_empty() {
        let line = Slots::new().with("line", s.history.clone());
        page.add("site_line", &line, None, vec![EntityRef::settlement(s.id)]);
    }
    page.founding();
    page.conquest();
    page.disaster();
    page.dynasty();
    page.ruin();
    page.export();
    if page.lines.len() < 2 {
        let base = page.base.clone();
        page.add("quiet", &base, None, vec![EntityRef::settlement(s.id)]);
    }
    page.lines.truncate(4);
    page.lines
}

/// One settlement's lines so far; each one drawn moves `rng` on, so they
/// are written in a fixed order.
struct Page<'a> {
    ctx: &'a Ctx<'a>,
    src: &'a Sources<'a>,
    /// The settlement's index.
    i: usize,
    rng: Stream,
    /// The slots every line can use.
    base: Slots,
    lines: Vec<HistoryHook>,
}

impl Page<'_> {
    fn add(&mut self, key: &str, slots: &Slots, year: Option<i32>, refs: Vec<EntityRef>) {
        let options = entries(&self.ctx.t.history.lore, key);
        let text = pick_fill(options, &mut self.rng, slots);
        if !text.is_empty() {
            self.lines.push(HistoryHook { text, year, refs });
        }
    }

    /// Who founded it, and when.
    fn founding(&mut self) {
        let (ctx, f) = (self.ctx, self.src.f);
        let year = f.year[self.i];
        let sl = self.base.clone().with("year", year.to_string());
        let (key, sl, from) = match f.parent[self.i] {
            Some(p) => {
                let parent = ctx.s(p);
                ("from", sl.with("parent", parent.name.clone()), parent.id)
            }
            None => ("root", sl, ctx.s(self.i).id),
        };
        self.add(key, &sl, Some(year), vec![EntityRef::settlement(from)]);
    }

    /// The first time it changed realms.
    fn conquest(&mut self) {
        let (ctx, Sources { h, ix, .. }) = (self.ctx, self.src);
        let Some(b) = ix.first_shift(h, ctx.s(self.i).id) else {
            return;
        };
        let war = ix
            .war_of_event(h, b.war_event)
            .map_or(String::new(), |w| w.name.clone());
        let sl = self
            .base
            .clone()
            .with("former", ctx.realm_name(b.from_realm))
            .with("war", war)
            .with("year", b.year.to_string());
        let key = if ctx.present - b.year <= crate::politics::realm::RECENT_CONQUEST {
            "captured_recent"
        } else {
            "captured"
        };
        let refs = vec![
            EntityRef::realm(b.from_realm),
            EntityRef::Event { id: b.war_event },
        ];
        self.add(key, &sl, Some(b.year), refs);
    }

    /// The worst disaster it lived through.
    fn disaster(&mut self) {
        let (ctx, Sources { h, ix, .. }) = (self.ctx, self.src);
        let s = ctx.s(self.i);
        let worst = ix
            .events_of(h, s.id)
            .filter(|e| e.severity >= 2 && is_disaster(e.kind))
            .max_by_key(|e| (e.severity, e.year));
        let Some(e) = worst else { return };
        let key = match e.kind {
            EventKind::Plague if s.tier.is_urban() => "plague",
            EventKind::Plague => "plague_small",
            EventKind::Flood => "flood",
            EventKind::Fire => "fire",
            EventKind::Famine => "famine",
            _ => "mine_collapse",
        };
        let sl = self
            .base
            .clone()
            .with("year", e.year.to_string())
            .with("event", crate::text::event_phrase(e));
        self.add(key, &sl, Some(e.year), vec![EntityRef::Event { id: e.id }]);
        // Half the time, at the event's home, the line goes on to say where it came from.
        if let (Some(story), Some(last)) = (&e.backstory, self.lines.last_mut()) {
            let mut rng = Stream::new(ctx.seed, "lore_story", s.id, 0);
            if e.settlements.first() == Some(&s.id) && rng.chance(500) {
                last.text = format!("{} {story}", last.text);
            }
        }
    }

    /// The house that rules from it.
    fn dynasty(&mut self) {
        let Some(r) = self.ctx.realms.iter().find(|r| r.seat == self.i) else {
            return;
        };
        let mut houses = self.src.h.dynasties.iter();
        let Some(d) = houses.find(|d| d.realm_id == r.id && d.to.is_none()) else {
            return;
        };
        let sl = self
            .base
            .clone()
            .with("house", d.name.clone())
            .with("year", d.from.to_string())
            .with("realm", r.name.clone());
        let refs = vec![EntityRef::Dynasty { id: d.id.clone() }];
        self.add("dynasty", &sl, Some(d.from), refs);
    }

    /// The ruin beside it, and what emptied it.
    fn ruin(&mut self) {
        let Sources { h, ix, .. } = self.src;
        let Some(r) = ix.ruin_near(h, self.ctx.s(self.i).id) else {
            return;
        };
        let sl = self
            .base
            .clone()
            .with("ruin", r.name.clone())
            .with("kind", r.kind.clone())
            .with("year", r.abandoned.to_string());
        let cause = r
            .cause_event
            .and_then(|c| h.event(c))
            .filter(|c| is_disaster(c.kind));
        let (key, sl) = match cause {
            Some(c) => (
                "ruin_caused",
                sl.with("event", crate::text::event_phrase(c)),
            ),
            None => ("ruin", sl),
        };
        let refs = vec![EntityRef::Ruin { id: r.id }];
        self.add(key, &sl, Some(r.abandoned), refs);
    }

    /// What it sells most of, and where to.
    fn export(&mut self) {
        let ctx = self.ctx;
        let flows = &self.src.econ.economy.flows;
        let top = self
            .src
            .flows_from
            .get(&ctx.s(self.i).id)
            .into_iter()
            .flatten()
            .filter_map(|&k| flows.get(k))
            .max_by(|a, b| a.value_sp.cmp(&b.value_sp).then(b.to.cmp(&a.to)));
        let Some(fl) = top else { return };
        let sl = self
            .base
            .clone()
            .with("good", ctx.t.good_label(&fl.good).to_string())
            .with("dest", ctx.name_of(fl.to));
        let refs = vec![EntityRef::good(&fl.good), EntityRef::settlement(fl.to)];
        self.add("export", &sl, None, refs);
    }
}
