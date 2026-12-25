//! Everything `tektomancer settle` writes is byte-identical across platforms, so the
//! code behind it uses only `+ - * /` and `sqrt`: libm may round differently.
//! The overlay renderer and the synthetic landscape write no `society/` file.

use std::path::Path;

const LIBM: &str = "hypot powi powf exp exp2 exp_m1 ln ln_1p log log2 log10 sin cos tan \
                    asin acos atan atan2 sinh cosh tanh cbrt sin_cos";

fn scan(dir: &Path, hits: &mut Vec<String>) {
    for path in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "render" {
                scan(&path, hits);
            }
            continue;
        }
        if !name.ends_with(".rs") || name == "synthetic.rs" {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        // Unit tests may compare against libm.
        let code = text.split("#[cfg(test)]").next().unwrap();
        for line in code.lines() {
            let line = line.split("//").next().unwrap();
            let calls = |f: &str| line.contains(&format!(".{f}("));
            if LIBM.split_whitespace().any(calls) {
                hits.push(format!("{}: {}", path.display(), line.trim()));
            }
        }
    }
}

#[test]
fn settle_outputs_use_no_libm() {
    let mut hits = Vec::new();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    scan(&src, &mut hits);
    assert_eq!(hits, Vec::<String>::new());
}
