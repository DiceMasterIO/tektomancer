//! Pinned outputs. `tests/golden/<name>.txt` of the including crate holds
//! `<case>  <blake3>` lines, so a change to any byte of an output shows, with
//! the case it is in. Run with `TEKTOMANCER_BLESS_GOLDEN=1` to rewrite the file after
//! an intended change, and read the diff.
#![allow(dead_code, clippy::unwrap_used)]

/// Checks the digest of every case against the file.
pub fn check(name: &str, cases: impl IntoIterator<Item = (String, Vec<u8>)>) {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden");
    let path = std::path::Path::new(dir).join(format!("{name}.txt"));
    let lines = cases
        .into_iter()
        .map(|(case, bytes)| format!("{case}  {}\n", blake3::hash(&bytes).to_hex()));
    let got: String = lines.collect();
    if std::env::var_os("TEKTOMANCER_BLESS_GOLDEN").is_some() {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&path, &got).unwrap();
    }
    let want = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(got, want, "{name} changed");
}
