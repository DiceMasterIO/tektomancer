//! The generated world tests share: MICRO, seed 42, the default fine recipe.
#![allow(dead_code, clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The world as `tektomancer generate` leaves it. Tests only read it.
pub fn plain() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        shared("micro42", "tektomancer", |dir| {
            let (size, limits) = (tektomancer::GenerateConfig::MICRO, Default::default());
            tektomancer::generate_from_fine_source(42, size, dir, limits).unwrap();
        })
    })
}

/// The directory `target/test-worlds/<name>`, which the first test program to
/// ask fills with `build`. Its stamp names the code of the crate `maker` and
/// of all it uses, so a change there builds it again. `TEKTOMANCER_TEST_WORLDS` names
/// another parent directory, whose worlds are used as they are.
pub fn shared(name: &str, maker: &str, build: impl FnOnce(&Path)) -> PathBuf {
    if let Some(given) = std::env::var_os("TEKTOMANCER_TEST_WORLDS") {
        return Path::new(&given).join(name);
    }
    let root = workspace();
    let dir = root.join("target/test-worlds").join(name);
    fs::create_dir_all(dir.parent().unwrap()).unwrap();
    let lock = fs::File::create(dir.with_extension("lock")).unwrap();
    lock.lock().unwrap();
    let (stamp, code) = (dir.join(".fixture-stamp"), fingerprint(&root, maker));
    if !fs::read_to_string(&stamp).is_ok_and(|built| built == code) {
        let _ = fs::remove_dir_all(&dir);
        build(&dir);
        // Last, so an interrupted build is not taken for a complete one.
        fs::write(stamp, code).unwrap();
    }
    dir
}

pub fn workspace() -> PathBuf {
    let mut above = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors();
    let root = above.find(|dir| dir.join("Cargo.lock").is_file());
    root.unwrap().to_owned()
}

/// Every file under `dir`, sorted.
pub fn files(dir: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(dir).unwrap().map(|e| e.unwrap().path());
    let mut out: Vec<_> = entries
        .flat_map(|path| {
            if path.is_dir() {
                files(&path)
            } else {
                vec![path]
            }
        })
        .collect();
    out.sort();
    out
}

/// A hash of the code and data of a crate and of every crate it uses.
fn fingerprint(root: &Path, maker: &str) -> String {
    let (mut found, mut todo) = (BTreeSet::new(), vec![maker.to_owned()]);
    while let Some(name) = todo.pop() {
        let manifest = root.join("crates").join(&name).join("Cargo.toml");
        let Ok(manifest) = fs::read_to_string(manifest) else {
            continue;
        };
        if found.insert(name) {
            let lines = manifest
                .lines()
                .skip_while(|line| *line != "[dependencies]");
            let used = lines.skip(1).take_while(|line| !line.starts_with('['));
            todo.extend(used.map(|line| line.split(['.', ' ']).next().unwrap().to_owned()));
        }
    }
    let mut hash = DefaultHasher::new();
    fs::read(root.join("Cargo.lock")).unwrap().hash(&mut hash);
    let part =
        |name: &String| ["src", "data", "assets"].map(|p| root.join("crates").join(name).join(p));
    for dir in found.iter().flat_map(part).filter(|dir| dir.is_dir()) {
        for path in files(&dir) {
            let inside = path.strip_prefix(root).unwrap();
            (inside, fs::read(&path).unwrap()).hash(&mut hash);
        }
    }
    format!("{:016x}", hash.finish())
}
