//! Integration tests of the settlement products, over the shared settled
//! world (seed 42, MICRO).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod built;
mod files;
#[path = "../../../../tests/support/golden.rs"]
mod golden;
mod plans;
#[path = "../../../../tests/support/society.rs"]
mod society;
#[path = "../../../../tests/support/temp.rs"]
mod temp;

use arda_people::{Notables, NotablesFile, SocietyFiles};
use society::{settled, world};
use std::path::{Path, PathBuf};

fn society_files() -> SocietyFiles {
    SocietyFiles::read(&settled().join("society")).unwrap()
}

fn stored() -> NotablesFile {
    arda_people::files::read(&settled().join("society/notables.json")).unwrap()
}

fn simulated() -> arda_society::Society {
    arda_people::files::read(&settled().join("society/society.json")).unwrap()
}

/// Writes `file` as `notables.json` in `dir` and opens it.
fn written(file: &NotablesFile, dir: &Path) -> (PathBuf, Notables) {
    let path = dir.join("notables.json");
    std::fs::write(&path, arda_people::notables::encode(&path, file).unwrap()).unwrap();
    let opened = Notables::open(&path).unwrap();
    (path, opened)
}

/// Copies the settled world's files that `keep` accepts into `to`.
fn copy_settled(to: &Path, keep: impl Fn(&Path) -> bool) {
    for file in world::files(settled()) {
        let inside = file.strip_prefix(settled()).unwrap();
        if keep(inside) {
            let target = to.join(inside);
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::copy(&file, target).unwrap();
        }
    }
}
