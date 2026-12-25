//! Tactical prefetch (goal 67; logic/16 §api-prefetch):
//! `POST /v1/tactical/prefetch` queues the cells around a centre, nearest
//! ring first, and a small pool of background workers warms their block,
//! JSON body and image pyramid caches.
//!
//! - **Never blocks requests.** The handler only touches the queue; workers
//!   are their own threads, and they render in the prefetch lane (`raw.rs`),
//!   never holding the request lane. A request for a cell a worker is
//!   rendering waits for that render instead of starting a second one.
//! - **Bounded.** At most [`QUEUE_CELLS`] cells wait, deduplicated; a full
//!   queue lets its oldest waiting cells (an earlier view's) go for the
//!   fresh ones. Cells warm nearest ring first, cardinal neighbours before
//!   diagonals ([`warm_order`]); images warm only for the first cells in
//!   that order whose renders and pyramids fit the configured caches beside
//!   the open cell's; the rest warm their JSON and blocks (review 3.6-5).
//! - **Isolated.** A job that panics is dropped; its worker carries on
//!   (review 3.6-7).
//! - **Invisible.** Warming fills the same caches under the same keys, so
//!   prefetching never changes any response's bytes; open-sea cells simply
//!   have nothing to warm, and the world edge clips the rings.

pub use super::prefetch_dto::{PrefetchAccepted, PrefetchCell, PrefetchRequest, PrefetchStatus};

use super::block::BlockRequest;
use super::pool::Pool;
use super::raw::Lane;
use super::world_routes::{extent, WINDOW_PPSQ};
use super::{Tactical, TacticalLimits};
use crate::error::{ServerError, ServerResult};
use crate::AppState;
use std::collections::{BTreeSet, VecDeque};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// Largest prefetch radius, in cells.
pub const MAX_RADIUS: u32 = 2;
/// Default prefetch radius.
pub const DEFAULT_RADIUS: u32 = 1;
/// Most cells waiting at once.
pub const QUEUE_CELLS: usize = 64;
/// Default worker count.
pub const DEFAULT_WORKERS: usize = 2;
/// Largest worker count.
pub const MAX_WORKERS: usize = 8;

/// The cells of rings `1..=radius` around `(gx, gy)` inside a `w × h`-cell
/// world, nearest ring first, each ring row-major.
#[must_use]
pub fn rings(gx: u32, gy: u32, radius: u32, (w, h): (u32, u32)) -> Vec<(u32, u32)> {
    let (cx, cy) = (i64::from(gx), i64::from(gy));
    let r = i64::from(radius);
    let mut out = Vec::new();
    for d in 1..=r {
        for y in cy - d..=cy + d {
            for x in cx - d..=cx + d {
                if (x - cx).abs().max((y - cy).abs()) != d {
                    continue;
                }
                if let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y)) {
                    if x < w && y < h {
                        out.push((x, y));
                    }
                }
            }
        }
    }
    out
}

/// The order neighbours warm in (indices into `cells`, which [`rings`]
/// lists row-major): nearest ring first, and within a ring the four
/// cardinal neighbours (straight steps, the likeliest next cell) before
/// the diagonals, so the image slots never all go to the north-west
/// diagonal (review 3.6-5).
#[must_use]
pub fn warm_order(gx: u32, gy: u32, cells: &[(u32, u32)]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..cells.len()).collect();
    order.sort_by_key(|&i| {
        let (x, y) = cells[i];
        let dx = i64::from(x).abs_diff(i64::from(gx));
        let dy = i64::from(y).abs_diff(i64::from(gy));
        (dx.max(dy), dx.min(dy), i)
    });
    order
}

/// How many neighbours may warm images at `ppsq` without evicting the open
/// cell: the renders and pyramids of that many cells, plus one, must fit
/// their caches.
#[must_use]
pub fn image_slots(limits: &TacticalLimits, ppsq: u32) -> usize {
    let edge = 64 * u64::from(ppsq);
    let raw = edge * edge * 4;
    let pyramid = raw + raw.div_ceil(3);
    let fit = |budget: usize, each: u64| usize::try_from(budget as u64 / each.max(1)).unwrap_or(0);
    fit(limits.render_cache_bytes, raw)
        .min(fit(limits.pyramid_cache_bytes, pyramid))
        .saturating_sub(1)
}

#[derive(Debug, Clone, Copy)]
struct Job {
    req: BlockRequest,
    ppsq: u32,
    image: bool,
    world: (i64, i64),
}

#[derive(Debug, Default)]
struct Queue {
    jobs: VecDeque<Job>,
    /// The cells waiting or warming, with their ppsq.
    known: BTreeSet<(BlockRequest, u32)>,
}

impl Queue {
    /// Queues `job` unless known; when the queue is full the oldest
    /// waiting job (from an earlier view) gives way, so fresh cells are
    /// never dropped for stale ones (review 3.6-5). Whether it was queued.
    fn push_fresh(&mut self, job: Job) -> bool {
        if self.known.contains(&(job.req, job.ppsq)) {
            return false;
        }
        while self.jobs.len() >= QUEUE_CELLS {
            let Some(old) = self.jobs.pop_front() else {
                break;
            };
            self.known.remove(&(old.req, old.ppsq));
        }
        self.known.insert((job.req, job.ppsq));
        self.jobs.push_back(job);
        true
    }
}

/// The prefetch queue and its worker pool.
#[derive(Debug)]
pub struct Prefetcher {
    pool: Arc<Pool<Queue>>,
    workers: usize,
}

impl Prefetcher {
    /// A queue served by `workers` threads (started on first use; 0
    /// disables prefetching: every cell is `dropped`).
    #[must_use]
    pub fn new(workers: usize) -> Self {
        Self {
            pool: Arc::new(Pool::new(Queue::default())),
            workers: workers.min(MAX_WORKERS),
        }
    }

    /// Queues `request` around its centre. Returns at once.
    ///
    /// # Errors
    /// 400 for a bad radius, ppsq or cell; 500 if no worker could start.
    pub fn submit(
        &self,
        state: &Arc<AppState>,
        request: &PrefetchRequest,
    ) -> ServerResult<PrefetchAccepted> {
        let radius = request.radius.unwrap_or(DEFAULT_RADIUS);
        if !(1..=MAX_RADIUS).contains(&radius) {
            return Err(ServerError::BadRequest(format!(
                "radius must be 1..={MAX_RADIUS}, not {radius}"
            )));
        }
        let ppsq = request.ppsq.unwrap_or(super::DEFAULT_PPSQ);
        let ppsq = super::routes::served_ppsq(ppsq, &WINDOW_PPSQ)?;
        let ((w, h), world) = extent(state);
        let (gx, gy) = (request.gx, request.gy);
        if gx >= w || gy >= h {
            return Err(ServerError::OutOfRange(format!(
                "cell {gx},{gy} is outside the {w}x{h}-cell world"
            )));
        }
        let slots = image_slots(state.tactical.limits(), ppsq);
        let demo = request.demo_overlays.unwrap_or(false);
        let ring = rings(gx, gy, radius, (w, h));
        let mut cells: Vec<PrefetchCell> = ring
            .iter()
            .map(|&(gx, gy)| PrefetchCell {
                gx,
                gy,
                status: PrefetchStatus::Dropped,
                image: false,
            })
            .collect();
        let mut s = self.pool.lock();
        self.pool
            .start(&mut s, ("prefetch", self.workers), state, work)?;
        for (rank, i) in warm_order(gx, gy, &ring).into_iter().enumerate() {
            let cell = &mut cells[i];
            cell.image = rank < slots;
            if self.workers == 0 {
                continue;
            }
            let mut req = BlockRequest::cell(cell.gx, cell.gy);
            if demo {
                req.demo_at = Some([i64::from(cell.gx), i64::from(cell.gy)]);
            }
            let queued = s.queue.push_fresh(Job {
                req,
                ppsq,
                image: cell.image,
                world,
            });
            cell.status = if queued {
                PrefetchStatus::Queued
            } else {
                PrefetchStatus::Pending
            };
        }
        let queue_len = u32::try_from(s.queue.jobs.len()).unwrap_or(u32::MAX);
        drop(s);
        self.pool.wake.notify_all();
        Ok(PrefetchAccepted {
            radius,
            ppsq,
            cells,
            queue_len,
        })
    }

    /// Tests: while `on`, jobs panic where they would warm (the worker
    /// must survive, review 3.6-7).
    #[doc(hidden)]
    pub fn inject_panic(&self, on: bool) {
        self.pool.lock().panic = on;
    }

    /// Waits until the queue is empty and no cell is warming, up to
    /// `timeout`; whether it became idle.
    #[must_use]
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        self.pool
            .wait(timeout, |s| s.queue.jobs.is_empty() && s.active == 0)
    }
}

impl Drop for Prefetcher {
    fn drop(&mut self) {
        self.pool.lock().closed = true;
        self.pool.wake.notify_all();
    }
}

/// One worker: take a cell, warm it, repeat until the state is gone.
fn work(pool: &Pool<Queue>, state: &Weak<AppState>) {
    while let Some(job) = pool.take(state, |q| q.jobs.pop_front()) {
        let panic = pool.lock().panic;
        if let Some(s) = state.upgrade() {
            let start = Instant::now();
            // A panicking job is dropped like a failed one; the worker
            // lives on (review 3.6-7).
            let outcome = crate::flight::isolate("prefetch job", || {
                if panic {
                    panic!("injected prefetch panic (tests)");
                }
                s.tactical.warm(&job.req, job.world, job.ppsq, job.image)
            });
            let outcome = match outcome {
                Ok(()) => "warm".to_owned(),
                Err(e) => e.to_string(),
            };
            eprintln!(
                "tektomancer-server tactical prefetch cell {},{} ppsq={} image={} {outcome} {:.3} ms",
                job.req.gsx0 / 64,
                job.req.gsy0 / 64,
                job.ppsq,
                u8::from(job.image),
                start.elapsed().as_secs_f64() * 1e3
            );
        }
        let mut s = pool.lock();
        s.active -= 1;
        s.queue.known.remove(&(job.req, job.ppsq));
        if s.queue.jobs.is_empty() && s.active == 0 {
            pool.changed.notify_all();
        }
    }
}

impl Tactical {
    /// Warms `req`'s composed block and JSON body at `ppsq`, and with
    /// `image` its render and tile pyramid (grid off), in the prefetch lane.
    ///
    /// # Errors
    /// Block, render or limit failures (open sea is `no_block`).
    pub fn warm(
        &self,
        req: &BlockRequest,
        world: (i64, i64),
        ppsq: u32,
        image: bool,
    ) -> ServerResult<()> {
        self.world_body(req, world, ppsq)?;
        if image {
            let (block, key) = self.world_render(req, world, ppsq, false)?;
            self.pyramid(&block.layout, &key, Lane::Prefetch)?;
        }
        Ok(())
    }

    /// Whether `req`'s image pyramid at `ppsq` (grid off) is cached.
    ///
    /// # Errors
    /// Block failures.
    pub fn image_warm(
        &self,
        req: &BlockRequest,
        world: (i64, i64),
        ppsq: u32,
    ) -> ServerResult<bool> {
        let (_, key) = self.world_render(req, world, ppsq, false)?;
        Ok(super::cached(&self.pyramids, &key)?.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rings go outward row by row, clipped to the world; within a ring the
    /// straight neighbours warm before the diagonal ones.
    #[test]
    fn the_nearest_cells_warm_first() {
        let ring = rings(5, 5, 2, (10, 10));
        let named = |cells: &[(u32, u32)]| {
            let names = cells.iter().map(|(x, y)| format!("{x}{y} "));
            names.collect::<String>()
        };
        let warm = warm_order(5, 5, &ring).into_iter().map(|i| ring[i]);
        let warm: Vec<_> = warm.collect();
        assert!(named(&warm).starts_with("54 45 65 56 44 64 46 66 53 "));
        assert!(named(&ring).starts_with("44 54 64 45 65 46 56 66 33 43 "));
        assert_eq!((ring.len(), warm.len()), (24, 24));
        assert_eq!(named(&rings(0, 0, 1, (10, 10))), "10 01 11 ");
        assert_eq!(named(&rings(9, 9, 1, (10, 10))), "88 98 89 ");
    }

    /// The oldest job of a full queue gives way to a new one.
    #[test]
    fn a_full_queue_drops_its_oldest_job() {
        let job = |gx| Job {
            req: BlockRequest::cell(gx, 0),
            ppsq: 64,
            image: false,
            world: (1 << 20, 1 << 20),
        };
        let mut queue = Queue::default();
        assert!((0..64).all(|gx| queue.push_fresh(job(gx))));
        assert!(!queue.push_fresh(job(3)) && queue.push_fresh(job(1_000)));
        let held = (queue.jobs.len(), queue.known.len());
        assert_eq!((held, queue.jobs[0].req.gsx0), ((64, 64), 64));
        assert!(queue.push_fresh(job(0)), "dropped jobs may come again");
    }

    /// At 64 pixels a square a render takes 64 MiB of the 768 and its
    /// pyramid 85.3 of 1,024: eleven fit, one of them the open cell's.
    #[test]
    fn images_warm_while_they_fit_beside_the_open_cell() {
        let mut limits = TacticalLimits::default();
        let slots = |ppsq| image_slots(&limits, ppsq);
        assert_eq!([16, 32, 64, 96, 128].map(slots), [190, 46, 10, 4, 1]);
        limits.render_cache_bytes = 1;
        assert_eq!(image_slots(&limits, 64), 0);
    }
}
