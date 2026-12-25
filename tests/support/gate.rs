//! Wall-clock release gates. `tools/release-gates.sh` runs every ignored test
//! named `gate_*` in release mode, one at a time, and reads the `GATE` lines.
#![allow(clippy::unwrap_used)]

/// Times the best of three runs of `work` against a budget in milliseconds.
pub fn gate<T>(name: &str, budget_ms: u32, mut work: impl FnMut() -> T) {
    let mut run = |_| {
        let start = std::time::Instant::now();
        std::hint::black_box(work());
        start.elapsed()
    };
    let ms = (0..3).map(&mut run).min().unwrap().as_secs_f64() * 1e3;
    println!("GATE {name} {ms:.3} {budget_ms}");
    assert!(ms <= f64::from(budget_ms), "{name}: {ms:.0} ms");
}
