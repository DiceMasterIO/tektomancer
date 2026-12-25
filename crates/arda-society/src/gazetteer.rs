//! A readable gazetteer of a [`Society`]: realms, rulers, relations, the
//! timeline, the economy, every settlement with its hooks, and the ruins.

use crate::history::EventKind;
use crate::input::{Tier, WorldSettlements};
use crate::politics::factions::FactionStance;
use crate::Society;
use std::collections::BTreeMap;

/// `12345` → `"12,345"`.
#[must_use]
pub fn thousands(v: u64) -> String {
    let s = v.to_string();
    let mut out = String::new();
    for (k, ch) in s.chars().enumerate() {
        if k > 0 && (s.len() - k).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// The gazetteer being written, with the names it looks up.
struct Page<'a> {
    society: &'a Society,
    world: &'a WorldSettlements,
    names: BTreeMap<u64, &'a str>,
    realm_names: BTreeMap<u64, &'a str>,
    text: String,
}

/// Renders the gazetteer. `world` supplies tiers, populations and functions.
#[must_use]
pub fn render(society: &Society, world: &WorldSettlements) -> String {
    let mut page = Page {
        society,
        world,
        names: world
            .settlements
            .iter()
            .map(|s| (s.id, s.name.as_str()))
            .collect(),
        realm_names: society
            .realms
            .iter()
            .map(|r| (r.state.id, r.state.name.as_str()))
            .collect(),
        text: String::new(),
    };
    let h = &society.history;
    page.line(&format!(
        "GAZETTEER OF THE WORLD, YEAR {}",
        page.year(h.present_year)
    ));
    page.line(&format!(
        "{} years reckoned {} (seed {}).",
        h.present_year, h.era, society.seed
    ));
    page.line("");
    page.line("== REALMS ==");
    page.realms();
    page.line("");
    page.line("== TIMELINE ==");
    page.timeline();
    page.line("");
    page.line("== ECONOMY (loads a year) ==");
    page.economy();
    page.line("");
    page.line("== SETTLEMENTS ==");
    page.settlements();
    page.line("");
    page.line("== RUINS ==");
    page.ruins();
    page.text
}

impl Page<'_> {
    fn line(&mut self, line: &str) {
        self.text.push_str(line);
        self.text.push('\n');
    }

    fn name(&self, id: u64) -> &str {
        self.names.get(&id).copied().unwrap_or("?")
    }

    fn year(&self, y: i32) -> String {
        format!("{y} {}", self.society.history.era_abbrev)
    }

    fn realms(&mut self) {
        let society = self.society;
        for r in &society.realms {
            let st = &r.state;
            self.line("");
            self.line(&format!(
                "{} ({}, {})",
                st.style, st.government_label, st.rank
            ));
            self.line(&format!(
                "  Seat {}. Formed {}. {} souls in {} settlements; {} culture.",
                self.name(st.seat),
                self.year(st.founded),
                thousands(st.population),
                st.members.len(),
                st.culture
            ));
            self.line(&format!(
                "  Ruler: {} {} of House {}, reigning since {} [{}].",
                st.ruler.title,
                st.ruler.regnal,
                st.ruler.house,
                self.year(st.ruler.since),
                st.ruler.role
            ));
            self.line(&format!(
                "  Levy: {}% of trade, about {} sp a year.",
                st.tax_pct,
                thousands(st.levy_sp)
            ));
            for v in &st.vassals {
                let g = if v.grievances.is_empty() {
                    String::new()
                } else {
                    format!(" Grievance: {}", v.grievances.join(" "))
                };
                self.line(&format!(
                    "  Vassal: {} {} of House {}, holding {} (loyalty {}).{g}",
                    v.title,
                    v.given,
                    v.house,
                    self.name(v.settlement),
                    v.loyalty
                ));
            }
            for rel in society
                .relations
                .iter()
                .filter(|x| x.a == st.id || x.b == st.id)
            {
                let other = if rel.a == st.id { rel.b } else { rel.a };
                self.line(&format!(
                    "  With {}: {} (score {}). {}",
                    self.realm_names.get(&other).copied().unwrap_or("?"),
                    rel.stance.label(),
                    rel.score,
                    rel.reasons.join(" ")
                ));
            }
            self.line("  Realm hooks:");
            for hk in &r.hooks {
                self.line(&format!(
                    "    * {} [{}, tension {}] {}",
                    hk.title, hk.kind, hk.tension, hk.text
                ));
            }
        }
    }

    fn timeline(&mut self) {
        let (h, world) = (&self.society.history, self.world);
        let tiers: BTreeMap<u64, Tier> = world.settlements.iter().map(|s| (s.id, s.tier)).collect();
        for e in &h.events {
            let keep = match e.kind {
                EventKind::Founding => e
                    .settlements
                    .first()
                    .and_then(|s| tiers.get(s))
                    .is_some_and(|t| *t != Tier::Hamlet),
                EventKind::Accession => false,
                EventKind::Flood | EventKind::Fire => e.severity >= 2,
                _ => true,
            };
            if keep {
                let span = e
                    .end_year
                    .filter(|&y| y != e.year)
                    .map_or(String::new(), |y| format!("–{y}"));
                let span = if e.ongoing {
                    "–present".to_string()
                } else {
                    span
                };
                self.line(&format!("  {:>4}{span:<6} {}. {}", e.year, e.title, e.text));
                if let Some(b) = &e.backstory {
                    self.line(&format!("{:>14}{b}", ""));
                }
            }
        }
    }

    fn economy(&mut self) {
        let (society, world) = (self.society, self.world);
        self.line(&format!(
            "  {:<14}{:>9}{:>9}{:>9}{:>9}{:>9}",
            "good", "made", "at home", "traded", "stored", "short"
        ));
        for g in &society.economy.goods {
            self.line(&format!(
                "  {:<14}{:>9}{:>9}{:>9}{:>9}{:>9}",
                g.label, g.produced, g.local_use, g.traded, g.stored, g.shortfall
            ));
        }
        self.line("  Busiest roads:");
        for t in society.economy.road_traffic.iter().take(6) {
            let road = world.roads.iter().find(|r| r.id == t.road);
            let ends = road.map_or(String::new(), |r| {
                format!(
                    "{} – {}",
                    self.name(r.from),
                    r.to.map_or("?", |id| self.name(id))
                )
            });
            self.line(&format!(
                "    road {} {ends}: {} sp a year ({})",
                t.road,
                thousands(t.value_sp),
                t.goods.join(", ")
            ));
        }
    }

    fn settlements(&mut self) {
        let (society, world) = (self.society, self.world);
        let mut order: Vec<&crate::input::Settlement> = world.settlements.iter().collect();
        order.sort_by_key(|s| {
            (
                s.realm_id,
                std::cmp::Reverse(s.tier),
                std::cmp::Reverse(s.population),
                s.id,
            )
        });
        // First record per id, as a scan per settlement found it (review round
        // 2 #29: that scan made the gazetteer quadratic).
        let mut by_id: std::collections::BTreeMap<u64, &crate::SettlementSociety> =
            std::collections::BTreeMap::new();
        for x in &society.settlements {
            by_id.entry(x.id).or_insert(x);
        }
        for s in order {
            let Some(&ss) = by_id.get(&s.id) else {
                continue;
            };
            self.line("");
            let from = ss
                .founded_from
                .map_or(String::new(), |p| format!(" from {}", self.name(p)));
            let funcs: Vec<&str> = s.functions.iter().map(|f| f.key()).collect();
            self.line(&format!(
                "{} — {} of {}, {} ({}). Founded {}{from}. Wealth {}, {:?}.",
                s.name,
                s.tier.key(),
                thousands(u64::from(s.population)),
                self.realm_names.get(&s.realm_id).copied().unwrap_or("?"),
                funcs.join(", "),
                self.year(ss.founded),
                s.wealth,
                ss.prosperity.trend
            ));
            let ec = &ss.economy;
            if !ec.key_goods.is_empty() {
                let kg: Vec<String> = ec
                    .key_goods
                    .iter()
                    .map(|k| format!("{} ({:?})", k.good, k.role).to_lowercase())
                    .collect();
                self.line(&format!(
                    "  Key goods: {}. Trade balance {} sp.",
                    kg.join(", "),
                    ec.trade_balance_sp
                ));
            }
            for f in &ss.factions {
                self.line(&format!(
                    "  Faction: {} ({}, influence {}): {}",
                    f.name,
                    f.kind_label,
                    f.influence,
                    f.goals.join("; ")
                ));
            }
            let mut rels: Vec<_> = ss.faction_relations.iter().collect();
            rels.sort_by_key(|r| match r.stance {
                FactionStance::Hostile => 0,
                FactionStance::Allied => 1,
                FactionStance::Rival => 2,
                FactionStance::Friendly => 3,
            });
            for r in rels.into_iter().take(6) {
                self.line(&format!("    {:?}: {}", r.stance, r.reason));
            }
            let notables: Vec<String> = ss
                .roles
                .iter()
                .map(|r| {
                    let stat = r
                        .stat_block
                        .clone()
                        .or_else(|| r.class.as_ref().map(|c| format!("{} {}", c.class, c.level)))
                        .unwrap_or_default();
                    let at = r
                        .building
                        .and_then(|b| ss.buildings.iter().find(|x| x.id == b))
                        .map_or(String::new(), |b| format!(" @{}#{}", b.function, b.id));
                    format!("{} [{stat}]{at}", r.title)
                })
                .collect();
            self.line(&format!("  Notables: {}", notables.join("; ")));
            for l in &ss.history_hooks {
                self.line(&format!("  ~ {}", l.text));
            }
            for hk in &ss.hooks {
                self.line(&format!(
                    "  * {} [{}, {}] {}",
                    hk.title, hk.kind, hk.tension, hk.text
                ));
            }
        }
    }

    fn ruins(&mut self) {
        let h = &self.society.history;
        for r in &h.ruins {
            self.line(&format!(
                "  {} — a ruined {} near {}, lived in {}–{}; emptied by {}.",
                r.name,
                r.kind,
                self.name(r.near),
                r.founded,
                r.abandoned,
                r.cause.replace('_', " ")
            ));
        }
    }
}
