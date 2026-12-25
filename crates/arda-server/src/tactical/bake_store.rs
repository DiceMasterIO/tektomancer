//! The bake job table and its result budget (1.0 task 04).
//!
//! Every job is keyed by its content-addressed id. Queued and running jobs
//! hold their parsed request; finished jobs hold their encoded tiles (or
//! their error) inside a byte budget. When a new result does not fit, the
//! oldest finished results are evicted first, in the order they finished;
//! there is no wall-clock TTL. A result larger than the whole budget is
//! refused (the job fails with `resource_limit`).

use super::bake_dto::{BakeRequestParsed, BakeState};
use super::dto::TacticalTilesDto;
use super::Encoded;
use crate::error::ApiErrorBody;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

/// Bytes a failed job is charged against the budget, so failures cannot
/// pile up without bound.
pub const FAILED_ENTRY_BYTES: u64 = 1 << 10;

/// Tile `(z, x, y)` of a set.
pub type TileId = (u32, u32, u32);

/// One finished tile set: encoded WebP tiles only.
#[derive(Debug)]
pub struct BakeResult {
    /// Pyramid geometry.
    pub tiles: TacticalTilesDto,
    /// Every tile, in `(z, x, y)` order.
    pub encoded: BTreeMap<TileId, Arc<Encoded>>,
    /// Sum of the encoded tile bytes.
    pub bytes: u64,
}

/// Where a job stands.
#[derive(Debug, Clone)]
pub enum Slot {
    /// Waiting, with its request.
    Queued(Arc<BakeRequestParsed>),
    /// Rendering now.
    Running(Arc<BakeRequestParsed>),
    /// Finished with tiles.
    Done(Arc<BakeResult>),
    /// Finished with an error.
    Failed(ApiErrorBody),
}

impl Slot {
    /// The wire state.
    #[must_use]
    pub const fn state(&self) -> BakeState {
        match self {
            Self::Queued(_) => BakeState::Queued,
            Self::Running(_) => BakeState::Running,
            Self::Done(_) => BakeState::Done,
            Self::Failed(_) => BakeState::Failed,
        }
    }

    fn charge(&self) -> u64 {
        match self {
            Self::Done(r) => r.bytes,
            Self::Failed(_) => FAILED_ENTRY_BYTES,
            Self::Queued(_) | Self::Running(_) => 0,
        }
    }
}

/// One job: its cell and where it stands.
#[derive(Debug, Clone)]
pub struct Entry {
    /// Cell column.
    pub gx: u32,
    /// Cell row.
    pub gy: u32,
    /// Output pixels per square.
    pub ppsq: u32,
    /// Whether the world grade applies.
    pub world_grade: bool,
    /// Posted items the bake ignores.
    pub ignored: super::bake_dto::BakeIgnored,
    /// Where the job stands.
    pub slot: Slot,
}

/// Every known job, the waiting order and the finished results' budget.
#[derive(Debug)]
pub struct Store {
    budget: u64,
    used: u64,
    jobs: BTreeMap<String, Entry>,
    /// Finished job ids, oldest first.
    finished: VecDeque<String>,
}

impl Store {
    /// An empty table holding finished results within `budget` bytes.
    #[must_use]
    pub const fn new(budget: u64) -> Self {
        Self {
            budget,
            used: 0,
            jobs: BTreeMap::new(),
            finished: VecDeque::new(),
        }
    }

    /// The job `id`.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.jobs.get(id)
    }

    /// The finished results' budget, bytes.
    #[must_use]
    pub const fn budget(&self) -> u64 {
        self.budget
    }

    /// Adds a queued job.
    pub fn queue(&mut self, id: String, entry: Entry) {
        self.forget(&id);
        self.jobs.insert(id, entry);
    }

    /// Marks a queued job running; `false` if it is gone or not queued.
    pub fn start(&mut self, id: &str) -> bool {
        match self.jobs.get_mut(id) {
            Some(e) => match &e.slot {
                Slot::Queued(r) => {
                    e.slot = Slot::Running(Arc::clone(r));
                    true
                }
                _ => false,
            },
            None => false,
        }
    }

    /// Records a running job's outcome, evicting the oldest finished
    /// results until it fits. Returns the evicted ids. A job deleted while
    /// it ran is not recorded; a result larger than the whole budget is
    /// recorded as `failed` with `too_big`.
    pub fn finish(&mut self, id: &str, outcome: Slot, too_big: ApiErrorBody) -> Vec<String> {
        if !matches!(self.jobs.get(id).map(|e| &e.slot), Some(Slot::Running(_))) {
            return Vec::new();
        }
        let outcome = if outcome.charge() > self.budget {
            Slot::Failed(too_big)
        } else {
            outcome
        };
        let need = outcome.charge();
        let mut evicted = Vec::new();
        while self.used + need > self.budget {
            let Some(old) = self.finished.pop_front() else {
                break;
            };
            if let Some(e) = self.jobs.remove(&old) {
                self.used -= e.slot.charge();
            }
            evicted.push(old);
        }
        if let Some(e) = self.jobs.get_mut(id) {
            e.slot = outcome;
            self.used += need;
            self.finished.push_back(id.to_owned());
        }
        evicted
    }

    /// Removes job `id` in any state; whether it existed.
    pub fn forget(&mut self, id: &str) -> bool {
        let Some(e) = self.jobs.remove(id) else {
            return false;
        };
        self.used -= e.slot.charge();
        self.finished.retain(|f| f != id);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::bake_dto::tests::request;
    use super::*;
    use BakeState::{Failed, Queued, Running};

    fn queued() -> Entry {
        let request = request(|_| ());
        Entry {
            gx: request.gx,
            gy: request.gy,
            ppsq: request.ppsq,
            world_grade: false,
            ignored: request.ignored,
            slot: Slot::Queued(Arc::new(request)),
        }
    }

    /// Ends a started job with `bytes` of tiles; the ids evicted for it.
    fn finish(s: &mut Store, id: &str, bytes: u64) -> String {
        let done = BakeResult {
            tiles: super::super::tiles_dto_sized(64, 64, 64),
            encoded: BTreeMap::new(),
            bytes,
        };
        let too_big = crate::ServerError::ResourceLimit("tiles".into());
        let too_big = too_big.body().error;
        s.finish(id, Slot::Done(Arc::new(done)), too_big).concat()
    }

    /// Finished sets leave oldest first, only as many as a new one needs;
    /// jobs still to do cost nothing and stay.
    #[test]
    fn finished_sets_share_a_budget() {
        let mut s = Store::new(10_000);
        for id in ["waits", "runs", "a", "b", "c", "d", "big", "gone"] {
            s.queue(id.into(), queued());
            assert!(id == "waits" || s.start(id) && !s.start(id));
        }
        // A set larger than the budget fails, and a failure is charged too.
        for (id, bytes, evicted, used) in [
            ("a", 4_000, "", 4_000),
            ("b", 6_000, "", 10_000),
            ("c", 3_000, "a", 9_000),
            ("d", 9_000, "bc", 9_000),
            ("big", 10_001, "d", FAILED_ENTRY_BYTES),
        ] {
            let out = finish(&mut s, id, bytes);
            assert_eq!((&*out, s.used), (evicted, used), "{id}");
        }
        let state = |id| s.get(id).map(|e| e.slot.state());
        let states = ["waits", "runs", "d", "big"].map(state);
        assert_eq!(states, [Some(Queued), Some(Running), None, Some(Failed)]);
        // A job deleted while it ran leaves nothing behind.
        assert!(s.forget("gone") && !s.forget("gone") && !s.start("gone"));
        assert!(finish(&mut s, "gone", 1).is_empty() && s.get("gone").is_none());
        assert!(s.forget("big") && s.used == 0);
    }
}
