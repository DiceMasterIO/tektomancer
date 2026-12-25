//! Background worker threads and the queue they serve, as prefetch
//! (`prefetch.rs`) and baking (`bake.rs`) use them. The threads start with
//! the first job and hold the server's state weakly, so they end with it.

use crate::error::{ServerError, ServerResult};
use crate::AppState;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

/// What the pool's lock guards: the queue and where its threads stand.
#[derive(Debug)]
pub(super) struct Shared<Q> {
    /// The jobs, as the pool's owner keeps them.
    pub(super) queue: Q,
    /// Jobs taken and not finished yet.
    pub(super) active: usize,
    /// The owner is gone: the threads end.
    pub(super) closed: bool,
    /// Tests: the next jobs panic instead of running.
    pub(super) panic: bool,
    started: bool,
}

/// Worker threads serving a queue `Q`.
#[derive(Debug)]
pub(super) struct Pool<Q> {
    shared: Mutex<Shared<Q>>,
    /// Wakes the threads: a job was queued, or the pool closed.
    pub(super) wake: Condvar,
    /// Wakes the callers of [`Self::wait`].
    pub(super) changed: Condvar,
}

impl<Q: Send + 'static> Pool<Q> {
    /// A pool over `queue`, its threads not started yet.
    pub(super) const fn new(queue: Q) -> Self {
        Self {
            shared: Mutex::new(Shared {
                queue,
                active: 0,
                closed: false,
                panic: false,
                started: false,
            }),
            wake: Condvar::new(),
            changed: Condvar::new(),
        }
    }

    /// Locks the queue, also after a holder panicked.
    pub(super) fn lock(&self) -> MutexGuard<'_, Shared<Q>> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts `count` threads named after `what`, each running `work`,
    /// unless they started already; `shared` is this pool's.
    ///
    /// # Errors
    /// [`ServerError::Internal`] when a thread cannot start.
    pub(super) fn start(
        self: &Arc<Self>,
        shared: &mut Shared<Q>,
        (what, count): (&str, usize),
        state: &Arc<AppState>,
        work: fn(&Self, &Weak<AppState>),
    ) -> ServerResult<()> {
        if shared.started {
            return Ok(());
        }
        for i in 0..count {
            let pool = Arc::clone(self);
            let state = Arc::downgrade(state);
            std::thread::Builder::new()
                .name(format!("arda-{what}-{i}"))
                .spawn(move || work(&pool, &state))
                .map_err(|e| ServerError::Internal(format!("{what} worker: {e}")))?;
        }
        shared.started = true;
        Ok(())
    }

    /// The next job `pick` finds in the queue, counted as active, waiting
    /// while there is none; `None` once the pool closed or `state` is gone.
    pub(super) fn take<J>(
        &self,
        state: &Weak<AppState>,
        pick: impl Fn(&mut Q) -> Option<J>,
    ) -> Option<J> {
        let mut s = self.lock();
        loop {
            if s.closed || state.strong_count() == 0 {
                return None;
            }
            if let Some(job) = pick(&mut s.queue) {
                s.active += 1;
                return Some(job);
            }
            s = self
                .wake
                .wait_timeout(s, Duration::from_secs(1))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Waits until `done`, up to `timeout`; whether it was.
    pub(super) fn wait(&self, timeout: Duration, done: impl Fn(&Shared<Q>) -> bool) -> bool {
        let deadline = Instant::now() + timeout;
        let mut s = self.lock();
        while !done(&s) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            s = self
                .changed
                .wait_timeout(s, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        true
    }
}
