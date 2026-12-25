//! A scratch directory, removed when dropped.
#![allow(dead_code, clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

pub struct Temp(PathBuf);

impl Temp {
    /// An empty directory no other test uses.
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let module = module_path!().replace("::", "-");
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("{module}-{}-{n}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        // A killed run with the same process id may have left one.
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl std::ops::Deref for Temp {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
