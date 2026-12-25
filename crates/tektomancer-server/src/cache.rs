//! A byte-bounded least-recently-used cache with deterministic eviction.
//!
//! Every server cache is one of these, so resident memory is the sum of the
//! configured budgets (goal-prompt §8: limits refuse, never silently grow).

use crate::error::{lock, ServerResult};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

struct Entry<V> {
    value: Arc<V>,
    bytes: usize,
    tick: u64,
}

/// LRU keyed by `K`, holding shared values whose sizes sum to at most `capacity` bytes.
pub struct ByteLru<K: Ord + Clone, V> {
    capacity: usize,
    used: usize,
    tick: u64,
    entries: BTreeMap<K, Entry<V>>,
    order: BTreeMap<u64, K>,
}

impl<K: Ord + Clone, V> ByteLru<K, V> {
    /// An empty cache that never holds more than `capacity` bytes.
    #[must_use]
    pub const fn new(capacity: usize) -> Self {
        Self {
            capacity,
            used: 0,
            tick: 0,
            entries: BTreeMap::new(),
            order: BTreeMap::new(),
        }
    }

    /// Returns a hit and marks it most recently used.
    pub fn get(&mut self, key: &K) -> Option<Arc<V>> {
        self.tick += 1;
        let tick = self.tick;
        let entry = self.entries.get_mut(key)?;
        self.order.remove(&entry.tick);
        entry.tick = tick;
        self.order.insert(tick, key.clone());
        Some(Arc::clone(&entry.value))
    }

    /// Inserts `value`, evicting least-recently-used entries until it fits.
    ///
    /// A value larger than the whole budget is returned uncached.
    pub fn insert(&mut self, key: K, value: Arc<V>, bytes: usize) -> Arc<V> {
        if bytes > self.capacity {
            return value;
        }
        self.remove(&key);
        while self.used + bytes > self.capacity {
            let Some((_, oldest)) = self.order.pop_first() else {
                break;
            };
            if let Some(gone) = self.entries.remove(&oldest) {
                self.used -= gone.bytes;
            }
        }
        self.tick += 1;
        self.order.insert(self.tick, key.clone());
        self.entries.insert(
            key,
            Entry {
                value: Arc::clone(&value),
                bytes,
                tick: self.tick,
            },
        );
        self.used += bytes;
        value
    }

    /// Drops `key`'s entry, if any.
    pub fn remove(&mut self, key: &K) {
        if let Some(old) = self.entries.remove(key) {
            self.order.remove(&old.tick);
            self.used -= old.bytes;
        }
    }

    /// Entries currently held.
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }
}

/// The value cached for `key`: on a miss `make` builds it, with the cache
/// unlocked, and it is charged its `bytes`.
pub(crate) fn cached<K: Ord + Clone, V>(
    cache: &Mutex<ByteLru<K, V>>,
    key: K,
    bytes: impl Fn(&V) -> usize,
    make: impl FnOnce() -> ServerResult<V>,
) -> ServerResult<Arc<V>> {
    if let Some(hit) = lock(cache)?.get(&key) {
        return Ok(hit);
    }
    let value = Arc::new(make()?);
    let bytes = bytes(&value);
    Ok(lock(cache)?.insert(key, value, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_least_recently_used_leave_first() {
        let mut lru = ByteLru::new(10);
        for key in [1, 2] {
            lru.insert(key, Arc::new(key), 4);
        }
        assert_eq!(lru.get(&1).as_deref(), Some(&1));
        lru.insert(3, Arc::new(3), 4);
        assert_eq!((lru.get(&2), lru.len(), lru.used), (None, 2, 8));
        // A value too large for the cache is handed back, another replaces
        // the one under its key, and exactly the capacity fits.
        assert_eq!(*lru.insert(1, Arc::new(9), 11), 9);
        assert_eq!((lru.get(&1).as_deref(), lru.used), (Some(&1), 8));
        lru.insert(3, Arc::new(30), 6);
        assert_eq!(lru.get(&3).as_deref(), Some(&30));
        assert_eq!((lru.len(), lru.used), (2, 10));
        lru.remove(&3);
        assert_eq!((lru.len(), lru.used), (1, 4));
    }
}
