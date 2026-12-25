//! A bounded, shared, lazily filled map.

use crate::MidzoomError;
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex};

/// Values by key, at most `cap` of them: a full cache is cleared before the
/// next value goes in.
#[derive(Debug)]
pub(crate) struct Cache<K, V> {
    map: Mutex<HashMap<K, Arc<V>>>,
    cap: usize,
}

impl<K: Eq + Hash, V> Cache<K, V> {
    pub(crate) fn new(cap: usize) -> Self {
        Self {
            map: Mutex::new(HashMap::new()),
            cap,
        }
    }

    /// The value under `key`, if kept.
    ///
    /// # Errors
    /// [`MidzoomError::Poisoned`].
    pub(crate) fn get(&self, key: &K) -> Result<Option<Arc<V>>, MidzoomError> {
        let map = self.map.lock().map_err(|_| MidzoomError::Poisoned)?;
        Ok(map.get(key).cloned())
    }

    /// Keeps `value` under `key` and returns it.
    ///
    /// # Errors
    /// [`MidzoomError::Poisoned`].
    pub(crate) fn put(&self, key: K, value: V) -> Result<Arc<V>, MidzoomError> {
        let value = Arc::new(value);
        let mut map = self.map.lock().map_err(|_| MidzoomError::Poisoned)?;
        if map.len() >= self.cap {
            map.clear();
        }
        map.insert(key, Arc::clone(&value));
        Ok(value)
    }
}
