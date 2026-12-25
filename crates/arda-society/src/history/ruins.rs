//! Ruins of abandoned settlements beside the road network. Each ruin was
//! emptied by a real event near it (plague, flood, war, famine, fire, mine
//! collapse) when one fits its lifetime, otherwise by a local cause.

use super::founding::Founding;
use super::{stories, templated_event, Event, EventKind, Ruin, Timeline};
use crate::ctx::Ctx;
use crate::input::{Road, Settlement, Tier};
use crate::names;
use crate::num::{i32_of, i64_of, isqrt, u64_of, u64_of_usize, usize_of};
use crate::refs::EntityRef;
use crate::rng::Stream;
use crate::tables::entries;
use crate::text::Slots;
use std::cmp::Reverse;

const LOCAL_CAUSES: [&str; 3] = ["well_failed", "raiders", "enclosure"];

fn cause_key(kind: EventKind) -> Option<&'static str> {
    Some(match kind {
        EventKind::Plague => "plague",
        EventKind::Flood => "flood",
        EventKind::War | EventKind::BorderShift => "war",
        EventKind::Famine => "famine",
        EventKind::Fire => "fire",
        EventKind::MineCollapse => "mine_collapse",
        _ => return None,
    })
}

/// Places ruins and pushes their abandonment events.
#[must_use]
pub fn ruins(ctx: &Ctx<'_>, f: &Founding, tl: &mut Timeline) -> Vec<Ruin> {
    let n = ctx.n();
    if n == 0 {
        return Vec::new();
    }
    let count = (n / 5).clamp(2, 60);
    let roads: Vec<&Road> = ctx
        .world
        .roads
        .iter()
        .filter(|r| r.to.is_some_and(|t| ctx.node(t).is_some()) && ctx.node(r.from).is_some())
        .collect();
    let mut out = Vec::with_capacity(count);
    for k in 0..count {
        let mut rng = Stream::new(ctx.seed, "ruin", u64_of_usize(k), 0);
        let place = place(ctx, &roads, &mut rng);
        let s = ctx.s(place.near);
        let year = i64::from(f.year[place.near]);
        let founded = i32_of(rng.range(year - 40, year + 60)).clamp(1, ctx.present - 40);
        let fate = fate(ctx, tl, s, founded, &mut rng);
        let former_tier = if rng.chance(300) {
            Tier::Village
        } else {
            Tier::Hamlet
        };
        let kind = rng
            .pick(entries(&ctx.t.history.ruin_kinds, former_tier.key()))
            .cloned()
            .unwrap_or_else(|| former_tier.key().to_string());
        let mut name = names::place(&ctx.t.names, &s.culture, &mut rng);
        while out.iter().any(|r: &Ruin| r.name == name)
            || ctx.world.settlements.iter().any(|x| x.name == name)
        {
            name = names::place(&ctx.t.names, &s.culture, &mut rng);
        }
        let mut ruin = Ruin {
            id: u32::try_from(k + 1).unwrap_or(u32::MAX),
            name,
            kind,
            former_tier,
            x_m: place.x_m,
            y_m: place.y_m,
            near: s.id,
            road: place.road,
            realm_id: s.realm_id,
            founded,
            abandoned: fate.year,
            cause: fate.cause,
            cause_event: fate.event,
            event: 0,
        };
        ruin.event = abandonment(ctx, tl, &ruin, s, &mut rng);
        out.push(ruin);
    }
    out
}

/// Where a ruin lies.
struct Place {
    /// Index of the settlement it is told of from.
    near: usize,
    road: Option<u64>,
    x_m: i64,
    y_m: i64,
}

/// A place beside a road, some way between its ends; beside a settlement in
/// a world without roads.
fn place(ctx: &Ctx<'_>, roads: &[&Road], rng: &mut Stream) -> Place {
    let Some(r) = rng.pick(roads) else {
        let near = usize_of(rng.below(u64_of_usize(ctx.n())));
        return Place {
            near,
            road: None,
            x_m: ctx.s(near).x_m + rng.range(-3000, 3000),
            y_m: ctx.s(near).y_m + rng.range(-3000, 3000),
        };
    };
    let a = ctx.node(r.from).unwrap_or(0);
    let b = r.to.and_then(|t| ctx.node(t)).unwrap_or(a);
    let (sa, sb) = (ctx.s(a), ctx.s(b));
    let (dx, dy) = (sb.x_m - sa.x_m, sb.y_m - sa.y_m);
    let t = rng.range(30, 70);
    let len = i64_of(isqrt(u64_of(dx * dx + dy * dy))).max(1);
    let off = rng.range(-2500, 2500);
    Place {
        near: if t < 50 { a } else { b },
        road: Some(r.id),
        x_m: sa.x_m + dx * t / 100 - dy * off / len,
        y_m: sa.y_m + dy * t / 100 + dx * off / len,
    }
}

/// How a place came to be left.
struct Fate {
    cause: String,
    /// The event behind it, if any.
    event: Option<u32>,
    year: i32,
}

/// What emptied a place near `s` founded in year `founded`: mostly the worst
/// thing that struck there, else a local cause.
fn fate(ctx: &Ctx<'_>, tl: &Timeline, s: &Settlement, founded: i32, rng: &mut Stream) -> Fate {
    let struck = |e: &&Event| {
        cause_key(e.kind).is_some()
            && e.year > founded + 10
            && e.year < ctx.present - 5
            && (e.settlements.contains(&s.id)
                || (e.kind == EventKind::Famine && e.realms.contains(&s.realm_id)))
    };
    let worst = tl
        .events
        .iter()
        .filter(struck)
        .max_by_key(|e| (e.severity, Reverse(e.year), Reverse(e.id)));
    let (cause, event, year) = match worst {
        Some(e) if rng.chance(800) => (
            cause_key(e.kind).unwrap_or("raiders"),
            Some(e.id),
            e.year + i32_of(rng.range(0, 3)),
        ),
        _ => {
            let cause = rng.pick(&LOCAL_CAUSES).copied().unwrap_or("raiders");
            let year = founded + i32_of(rng.range(30, 160));
            (cause, None, year.min(ctx.present - 8))
        }
    };
    Fate {
        cause: cause.to_string(),
        event,
        year: year.max(founded + 5).min(ctx.present - 1),
    }
}

/// Pushes the event that tells how `ruin`, near `s`, was left.
fn abandonment(
    ctx: &Ctx<'_>,
    tl: &mut Timeline,
    ruin: &Ruin,
    s: &Settlement,
    rng: &mut Stream,
) -> u32 {
    let slots = Slots::new()
        .with("ruin", ruin.name.clone())
        .with("kind", ruin.kind.clone())
        .with("settlement", s.name.clone())
        .with("year", ruin.abandoned.to_string())
        .with("realm", ctx.realm_name(s.realm_id));
    let key = format!("abandon_{}", ruin.cause);
    let mut e = templated_event(
        &ctx.t.history,
        EventKind::Abandonment,
        ruin.abandoned,
        (&key, &key),
        &slots,
        rng,
    );
    e.refs.push(EntityRef::Ruin { id: ruin.id });
    e.realms.push(s.realm_id);
    if let Some(cause) = ruin.cause_event.and_then(|c| tl.get(c)) {
        // A border shift is told as the war behind it.
        let war = match cause.kind {
            EventKind::BorderShift => cause.cause.and_then(|w| tl.get(w)),
            _ => None,
        };
        let told = war.unwrap_or(cause);
        let slots = slots
            .with("event", crate::text::event_phrase(told))
            .with("event_year", told.year.to_string());
        let story = format!("ruin_{}", ruin.cause);
        stories::tell(ctx, &mut e, &story, Some(told), &slots, rng);
    }
    // The cause on record is the event itself, not the war told of.
    e.cause = ruin.cause_event;
    tl.push(e)
}
