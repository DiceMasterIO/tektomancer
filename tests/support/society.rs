//! The shared world with settlements, roads, realms, history and notables.
#![allow(dead_code, clippy::unwrap_used)]

#[path = "world.rs"]
pub mod world;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The world after `tektomancer settle` and `tektomancer society build`. Tests only read it.
pub fn settled() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let plain = world::plain();
        world::shared("micro42-society", "tektomancer-people", |dir| {
            for file in world::files(plain) {
                let to = dir.join(file.strip_prefix(plain).unwrap());
                std::fs::create_dir_all(to.parent().unwrap()).unwrap();
                std::fs::copy(&file, to).unwrap();
            }
            tektomancer_settle::generate(dir, tektomancer_settle::grid::MEMORY_BUDGET).unwrap();
            tektomancer_people::build(dir).unwrap();
        })
    })
}
