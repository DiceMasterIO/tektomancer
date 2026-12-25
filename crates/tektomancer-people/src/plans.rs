//! The town plans held in memory, bounded in count and in bytes, the plans
//! being drawn included.

use crate::PeopleError;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use tektomancer_town::TownPlan;

/// Town plans kept in memory, at most.
pub const PLAN_CACHE: usize = 64;
/// Bytes of town plans held in memory: cached ([`plan_bytes`] each) and
/// being drawn ([`plan_estimate`] each, reserved before drawing). A
/// village's plan is a few MB; a default-size world's largest city holds a
/// half-gigabyte square grid, so the count alone does not bound memory.
/// The most recently drawn plan stays even when it alone is larger, and a
/// plan whose estimate alone is larger is drawn when no other is.
pub const PLAN_CACHE_BYTES: u64 = 768 << 20;
/// [`plan_estimate`]'s bytes a person.
pub const PLAN_BYTES_PER_PERSON: u64 = 8 << 10;
/// [`plan_estimate`]'s bytes for any plan.
pub const PLAN_FLOOR_BYTES: u64 = 16 << 20;

/// The bytes reserved while `s`'s plan is drawn: [`PLAN_BYTES_PER_PERSON`]
/// a person plus [`PLAN_FLOOR_BYTES`]. Seed-42 plans stay under it: MICRO
/// hamlets to 5.6 MB, villages to 16.1 MB, towns and cities 4 to 7.3 KiB
/// a person; the default-size world's largest city, 91,535 people, is
/// 509 MB against 767 MB.
#[must_use]
pub fn plan_estimate(s: &tektomancer_settle::model::Settlement) -> u64 {
    u64::from(s.population) * PLAN_BYTES_PER_PERSON + PLAN_FLOOR_BYTES
}

/// Resident bytes charged for a town plan: its square grid exactly (it is
/// not serialised) plus twice its JSON for everything else.
#[must_use]
pub fn plan_bytes(plan: &TownPlan) -> u64 {
    /// Counts bytes written, keeping none.
    struct Count(u64);
    impl std::io::Write for Count {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0 += buf.len() as u64;
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let g = &plan.grid;
    let grid = std::mem::size_of_val(g.kind.as_slice())
        + std::mem::size_of_val(g.street.as_slice())
        + std::mem::size_of_val(g.plot.as_slice())
        + std::mem::size_of_val(g.building.as_slice())
        + std::mem::size_of_val(g.height.as_slice())
        + std::mem::size_of_val(g.slope.as_slice())
        + std::mem::size_of_val(g.depth.as_slice());
    let mut json = Count(0);
    // Serialising into a counter cannot fail; a failure charges the grid.
    let _ = serde_json::to_writer(&mut json, plan);
    (grid as u64).saturating_add(json.0.saturating_mul(2))
}

/// Runs `draw` (a plan draw, parallel inside) in a pool of its own, from a
/// thread outside every rayon pool. [`PlanCache::get_or_draw`] can wait for
/// another draw's reservation, so a draw must never run where that wait can
/// be stacked on top of it: a rayon worker drawing, or helping a draw,
/// steals other jobs while it joins, and one of them may be a call that
/// waits for the very draw below it on the same stack. The draw pool runs
/// only draw work, and a plain thread waits for it without stealing.
pub(crate) fn draw_apart<T: Send>(draw: impl FnOnce() -> T + Send) -> Result<T, PeopleError> {
    static POOL: std::sync::OnceLock<Option<rayon::ThreadPool>> = std::sync::OnceLock::new();
    let pool = POOL
        .get_or_init(|| {
            rayon::ThreadPoolBuilder::new()
                .thread_name(|i| format!("plan-{i}"))
                .build()
                .ok()
        })
        .as_ref()
        .ok_or_else(|| PeopleError::World("the plan-drawing threads could not start".into()))?;
    Ok(std::thread::scope(|scope| {
        scope
            .spawn(|| pool.install(draw))
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    }))
}

/// Town plans by settlement id; `None` for a settlement without one.
pub(crate) struct PlanCache {
    plans: Mutex<Plans>,
    /// Signalled when a draw releases its reservation.
    drawn: Condvar,
    /// The largest [`plan_bytes`] drawn since opening.
    largest: AtomicU64,
}

struct Cached {
    /// When it was last used.
    tick: u64,
    plan: Arc<Option<TownPlan>>,
    /// Its [`plan_bytes`].
    bytes: u64,
}

/// The cached plans and the bytes reserved by plans being drawn.
struct Plans {
    tick: u64,
    cache: BTreeMap<u64, Cached>,
    drawing: u64,
    /// Settlements whose plan is being drawn now: another caller waits for
    /// that draw instead of drawing the same plan again (a cold block's
    /// town and fields layers ask for the same plans at once).
    in_flight: BTreeSet<u64>,
    /// [`PLAN_CACHE_BYTES`], or a test's smaller budget.
    budget: u64,
}

impl Plans {
    fn next_tick(&mut self) -> u64 {
        self.tick += 1;
        self.tick
    }

    fn cached_bytes(&self) -> u64 {
        self.cache
            .values()
            .map(|e| e.bytes)
            .fold(0, u64::saturating_add)
    }

    /// Evicts least recently used plans (sparing the newest when `spare`)
    /// while the cache holds too many, or it and the draws, plus `extra`,
    /// reserve more than the budget.
    fn evict(&mut self, extra: u64, spare: bool) {
        let floor = usize::from(spare);
        while self.cache.len() > floor
            && (self.cache.len() > PLAN_CACHE
                || self.cached_bytes() + self.drawing + extra > self.budget)
        {
            let oldest = self.cache.iter().min_by_key(|(_, e)| e.tick);
            if let Some(k) = oldest.map(|(k, _)| *k) {
                self.cache.remove(&k);
            }
        }
    }
}

/// A draw's reservation, released when dropped (also on failure).
struct Reserved<'a> {
    cache: &'a PlanCache,
    bytes: u64,
    /// The settlement being drawn, no longer in flight once dropped.
    id: u64,
}

impl Drop for Reserved<'_> {
    fn drop(&mut self) {
        let mut g = self
            .cache
            .plans
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        g.drawing = g.drawing.saturating_sub(self.bytes);
        g.in_flight.remove(&self.id);
        drop(g);
        self.cache.drawn.notify_all();
    }
}

impl PlanCache {
    pub fn new() -> Self {
        Self {
            plans: Mutex::new(Plans {
                tick: 0,
                cache: BTreeMap::new(),
                drawing: 0,
                in_flight: BTreeSet::new(),
                budget: PLAN_CACHE_BYTES,
            }),
            drawn: Condvar::new(),
            largest: AtomicU64::new(0),
        }
    }

    fn poisoned<T>(_: PoisonError<T>) -> PeopleError {
        PeopleError::World("plan cache poisoned".into())
    }

    fn lock(&self) -> Result<MutexGuard<'_, Plans>, PeopleError> {
        self.plans.lock().map_err(Self::poisoned)
    }

    /// The cached plan of settlement `id`, else the one `draw` makes.
    ///
    /// `draw` runs once `estimate` bytes are reserved within the budget
    /// beside the cache and the other draws (evicting cached plans first);
    /// otherwise the call waits for a draw to finish. A plan larger than the
    /// whole budget is drawn alone.
    ///
    /// # Errors
    /// A poisoned cache, or `draw`'s own error (nothing is cached then).
    pub fn get_or_draw(
        &self,
        id: u64,
        estimate: u64,
        draw: impl FnOnce() -> Result<Option<TownPlan>, PeopleError>,
    ) -> Result<Arc<Option<TownPlan>>, PeopleError> {
        let reserved = {
            let mut g = self.lock()?;
            loop {
                let tick = g.next_tick();
                if let Some(hit) = g.cache.get_mut(&id) {
                    hit.tick = tick;
                    return Ok(Arc::clone(&hit.plan));
                }
                if !g.in_flight.contains(&id) {
                    g.evict(estimate, false);
                    if g.drawing == 0 || g.cached_bytes() + g.drawing + estimate <= g.budget {
                        g.drawing += estimate;
                        g.in_flight.insert(id);
                        break Reserved {
                            cache: self,
                            bytes: estimate,
                            id,
                        };
                    }
                }
                g = self.drawn.wait(g).map_err(Self::poisoned)?;
            }
        };
        let plan = draw()?;
        let bytes = plan.as_ref().map_or(0, plan_bytes);
        self.largest.fetch_max(bytes, Ordering::Relaxed);
        let plan = Arc::new(plan);
        {
            let mut g = self.lock()?;
            let entry = Cached {
                tick: g.next_tick(),
                plan: Arc::clone(&plan),
                bytes,
            };
            g.cache.insert(id, entry);
            // The plan now stands in for this draw's reservation, which
            // goes when `reserved` drops; the newest entry is spared.
            g.drawing = g.drawing.saturating_sub(estimate);
            g.evict(0, true);
            g.drawing += estimate;
        }
        drop(reserved);
        Ok(plan)
    }

    /// Sum of the cached plans' [`plan_bytes`].
    pub fn cached_bytes(&self) -> Result<u64, PeopleError> {
        Ok(self.lock()?.cached_bytes())
    }

    /// Bytes reserved by plans being drawn now.
    pub fn drawing_bytes(&self) -> Result<u64, PeopleError> {
        Ok(self.lock()?.drawing)
    }

    /// Replaces [`PLAN_CACHE_BYTES`].
    pub fn set_budget(&self, bytes: u64) {
        if let Ok(mut g) = self.lock() {
            g.budget = bytes;
        }
    }

    /// The largest [`plan_bytes`] drawn since opening, cached or not.
    pub fn largest_drawn(&self) -> u64 {
        self.largest.load(Ordering::Relaxed)
    }
}
