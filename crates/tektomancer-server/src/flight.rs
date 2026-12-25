//! Single-flight builds, cancellable gates and request cancellation
//! (review 3.6-1, 3.6-2; logic/16 §api-cache).
//!
//! - [`Flights`]: a key builds at most once at a time. A request for a key
//!   already building waits for that build and takes its result; if the
//!   build fails or is cancelled, one waiter takes over.
//! - [`Gate`]: at most `n` holders at a time (a render lane, the encode
//!   slot, composition). Waiting is cancellable, and tests can hold a gate
//!   shut to line requests up behind it.
//! - [`Cancel`]: set when a request's future is dropped (its client went
//!   away). Work running for it checks [`check`] before each costly stage
//!   and while waiting at a flight or gate, so abandoned requests leave
//!   the queue instead of rendering ahead of live ones. A stage already
//!   running finishes; nothing it caches can differ, so bytes stay
//!   deterministic.
//!
//! The current request's token travels in a thread-local set by
//! [`Cancel::scope`] around the blocking work, so the tactical code reads
//! it without threading a parameter through every call. Work outside a
//! scope (prefetch and bake workers) is never cancelled.

use crate::error::{ServerError, ServerResult};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// How often a parked waiter rechecks its cancellation flag.
const TICK: Duration = Duration::from_millis(20);

thread_local! {
    static CURRENT: RefCell<Option<Cancel>> = const { RefCell::new(None) };
}

/// A request's cancellation flag.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    /// Marks the request abandoned.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// Whether the request was abandoned.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    /// Runs `work` with this token as the thread's current one.
    pub fn scope<T>(&self, work: impl FnOnce() -> T) -> T {
        struct Restore(Option<Cancel>);
        impl Drop for Restore {
            fn drop(&mut self) {
                let old = self.0.take();
                CURRENT.with(|c| *c.borrow_mut() = old);
            }
        }
        let old = CURRENT.with(|c| c.borrow_mut().replace(self.clone()));
        let _restore = Restore(old);
        work()
    }

    /// A guard that cancels this token when dropped, unless disarmed: the
    /// async side of a request holds it while the blocking work runs.
    #[must_use]
    pub fn on_drop(&self) -> CancelOnDrop {
        CancelOnDrop(Some(self.clone()))
    }
}

/// Cancels its token when dropped before [`CancelOnDrop::disarm`].
#[derive(Debug)]
pub struct CancelOnDrop(Option<Cancel>);

impl CancelOnDrop {
    /// The work finished: dropping no longer cancels.
    pub fn disarm(mut self) {
        self.0 = None;
    }
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(c) = self.0.take() {
            c.cancel();
        }
    }
}

/// Stops the current request's work (if any) when its client went away.
///
/// # Errors
/// [`ServerError::Busy`] (never sent: the client is gone).
pub fn check() -> ServerResult<()> {
    if CURRENT.with(|c| c.borrow().as_ref().is_some_and(Cancel::is_cancelled)) {
        Err(ServerError::Busy(
            "the request was abandoned before its work ran".into(),
        ))
    } else {
        Ok(())
    }
}

/// Runs `work`, turning a panic into [`ServerError::Internal`] naming
/// `what`, so a background worker survives a bug in one job (review 3.6-7).
///
/// # Errors
/// `work`'s errors, or `internal` when it panicked.
pub fn isolate<T>(what: &str, work: impl FnOnce() -> ServerResult<T>) -> ServerResult<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|payload| {
        let detail = payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic".into());
        Err(ServerError::Internal(format!("{what} panicked: {detail}")))
    })
}

fn relock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Counts a parked waiter for as long as it lives.
struct Parked<'a>(&'a AtomicUsize);

impl<'a> Parked<'a> {
    fn new(n: &'a AtomicUsize) -> Self {
        n.fetch_add(1, Ordering::SeqCst);
        Self(n)
    }
}

impl Drop for Parked<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Keys building now; see the module docs.
#[derive(Debug)]
pub struct Flights<K> {
    set: Mutex<BTreeSet<K>>,
    done: Condvar,
    parked: AtomicUsize,
}

impl<K> Default for Flights<K> {
    fn default() -> Self {
        Self {
            set: Mutex::new(BTreeSet::new()),
            done: Condvar::new(),
            parked: AtomicUsize::new(0),
        }
    }
}

/// Clears an in-flight key and wakes its waiters, even on a panic.
struct Landing<'a, K: Ord> {
    flights: &'a Flights<K>,
    key: &'a K,
}

impl<K: Ord> Drop for Landing<'_, K> {
    fn drop(&mut self) {
        relock(&self.flights.set).remove(self.key);
        self.flights.done.notify_all();
    }
}

impl<K: Ord + Clone> Flights<K> {
    /// `lookup`'s value, or `build`'s, built by this caller alone: while
    /// another caller builds `key`, this one waits and looks up again.
    ///
    /// # Errors
    /// `lookup`'s or `build`'s errors; [`check`]'s when the current request
    /// is abandoned before its build starts.
    pub fn run<V>(
        &self,
        key: &K,
        lookup: impl Fn() -> ServerResult<Option<V>>,
        build: impl FnOnce() -> ServerResult<V>,
    ) -> ServerResult<V> {
        if let Some(v) = lookup()? {
            return Ok(v);
        }
        {
            let mut set = relock(&self.set);
            if set.contains(key) {
                let _parked = Parked::new(&self.parked);
                while set.contains(key) {
                    check()?;
                    set = self
                        .done
                        .wait_timeout(set, TICK)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                }
            }
            if let Some(v) = lookup()? {
                return Ok(v);
            }
            check()?;
            set.insert(key.clone());
        }
        let _landing = Landing { flights: self, key };
        build()
    }

    /// Callers waiting for another's build now (tests).
    #[must_use]
    pub fn parked(&self) -> usize {
        self.parked.load(Ordering::SeqCst)
    }
}

#[derive(Debug, Default)]
struct GateState {
    inside: usize,
    hold: bool,
}

/// At most `capacity` holders at a time; see the module docs.
#[derive(Debug)]
pub struct Gate {
    capacity: usize,
    state: Mutex<GateState>,
    free: Condvar,
    parked: AtomicUsize,
}

impl Default for Gate {
    fn default() -> Self {
        Self::new(1)
    }
}

/// One place inside a [`Gate`], given back on drop (even on a panic).
#[derive(Debug)]
pub struct Pass<'a>(&'a Gate);

impl Drop for Pass<'_> {
    fn drop(&mut self) {
        relock(&self.0.state).inside -= 1;
        self.0.free.notify_all();
    }
}

impl Gate {
    /// A gate admitting `capacity` holders (at least one).
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            state: Mutex::new(GateState::default()),
            free: Condvar::new(),
            parked: AtomicUsize::new(0),
        }
    }

    /// Waits for a place. An abandoned request gives up its wait.
    ///
    /// # Errors
    /// [`check`]'s when the current request is abandoned.
    pub fn enter(&self) -> ServerResult<Pass<'_>> {
        check()?;
        let mut s = relock(&self.state);
        if s.hold || s.inside >= self.capacity {
            let _parked = Parked::new(&self.parked);
            while s.hold || s.inside >= self.capacity {
                check()?;
                s = self
                    .free
                    .wait_timeout(s, TICK)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            }
        }
        s.inside += 1;
        Ok(Pass(self))
    }

    /// Tests: while `on`, nobody new enters.
    pub fn hold(&self, on: bool) {
        relock(&self.state).hold = on;
        self.free.notify_all();
    }

    /// Callers waiting at the gate now (tests).
    #[must_use]
    pub fn parked(&self) -> usize {
        self.parked.load(Ordering::SeqCst)
    }

    /// Holders inside now.
    #[cfg(test)]
    fn inside(&self) -> usize {
        relock(&self.state).inside
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_for(parked: impl Fn() -> usize, n: usize) {
        while parked() != n {
            std::thread::yield_now();
        }
    }

    #[test]
    fn callers_of_one_key_build_once() {
        let (flights, gate) = (Flights::<u32>::default(), Gate::default());
        let built = Mutex::new(None);
        let cached = || Ok(*built.lock().unwrap());
        let build = || {
            let _pass = gate.enter()?;
            assert_eq!(built.lock().unwrap().replace(42), None, "built twice");
            Ok(42)
        };
        gate.hold(true);
        std::thread::scope(|s| {
            let run = || flights.run(&7, cached, build).unwrap();
            let callers = [(); 8].map(|()| s.spawn(run));
            wait_for(|| flights.parked() + gate.parked(), 8);
            gate.hold(false);
            assert_eq!(callers.map(|c| c.join().unwrap()), [42; 8]);
        });
    }

    /// An abandoned build leaves the gate, and a caller that waited for it
    /// builds instead.
    #[test]
    fn a_waiter_takes_over_an_abandoned_build() {
        let (flights, gate) = (Flights::<u32>::default(), Gate::default());
        let cancel = Cancel::default();
        let build = |v| flights.run(&1, || Ok(None), || gate.enter().map(|_| v));
        gate.hold(true);
        std::thread::scope(|s| {
            let owner = s.spawn(|| cancel.scope(|| build(1)));
            wait_for(|| gate.parked(), 1);
            let waiter = s.spawn(|| build(2));
            wait_for(|| flights.parked(), 1);
            drop(cancel.on_drop());
            assert!(matches!(owner.join().unwrap(), Err(ServerError::Busy(_))));
            gate.hold(false);
            assert_eq!(waiter.join().unwrap().unwrap(), 2);
        });
        assert!(cancel.is_cancelled() && check().is_ok());
        let served = Cancel::default();
        served.on_drop().disarm();
        assert!(!served.is_cancelled());
    }

    /// Two places, given back also by a holder that panics.
    #[test]
    fn a_gate_admits_its_capacity() {
        let gate = Gate::new(2);
        let first = gate.enter().unwrap();
        let broken = isolate("job", || {
            let _pass = gate.enter()?;
            assert_eq!(gate.inside(), 3, "a fault");
            Ok(())
        });
        let refusal = broken.unwrap_err().to_string();
        assert!(refusal.contains("job panicked: assertion"), "{refusal}");
        let second = gate.enter().unwrap();
        std::thread::scope(|s| {
            let third = s.spawn(|| gate.enter().is_ok());
            wait_for(|| gate.parked(), 1);
            drop(first);
            assert!(third.join().unwrap());
        });
        assert_eq!((gate.inside(), gate.parked()), (1, 0));
        drop(second);
        assert_eq!(gate.inside(), 0);
    }
}
