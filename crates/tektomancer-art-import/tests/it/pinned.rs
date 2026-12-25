//! Digests of every file an import writes: the library, its report and the
//! contact sheet.

use crate::temp::Temp;
use crate::{fixtures, golden, placeholder};
use std::path::{Path, PathBuf};
use tektomancer_art_import::report::{Report, Status};
use tektomancer_art_import::{import, ImportOptions};
use tektomancer_tactical::Library;

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let path = e.unwrap().path();
        if path.is_dir() {
            files(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// `text` with the scratch directory `root` written `$T` and the paths in it
/// with `/`, whatever the system writes.
fn portable(text: &str, root: &Path) -> String {
    let plain = root.to_string_lossy().into_owned();
    let mut text = text.to_owned();
    // JSON doubles every backslash of a Windows path.
    for (dir, sep) in [(plain.replace('\\', r"\\"), r"\\"), (plain, r"\")] {
        let mut parts = text.split(&dir);
        let mut out = parts.next().unwrap_or_default().to_owned();
        for rest in parts {
            let (path, after) = rest.split_at(rest.find([' ', ':', '"']).unwrap_or(rest.len()));
            out += "$T";
            out += &path.replace(sep, "/");
            out += after;
        }
        text = out;
    }
    text
}

/// `(path, bytes)` of every file under `root/out`, the scratch directory's
/// name replaced.
fn outputs(root: &Path, run: &str) -> Vec<(String, Vec<u8>)> {
    let mut all = Vec::new();
    files(&root.join("out"), &mut all);
    all.sort();
    let case = |path: PathBuf| {
        let name = path.strip_prefix(root.join("out")).unwrap();
        let mut bytes = std::fs::read(&path).unwrap();
        if path.file_stem().is_some_and(|s| s == "report") {
            bytes = portable(std::str::from_utf8(&bytes).unwrap(), root).into_bytes();
        }
        let name = name.to_string_lossy().replace('\\', "/");
        (format!("{run}/{name}"), bytes)
    };
    all.into_iter().map(case).collect()
}

fn status(r: &Report, id: &str) -> Status {
    r.assets.iter().find(|a| a.id == id).unwrap().status
}

/// Over the placeholders, with a manifest, a palette grade and a sheet.
fn full(root: &Path) -> Report {
    let manifest = fixtures::write_everything(&root.join("raw"));
    std::fs::write(root.join("import.toml"), manifest).unwrap();
    import(&ImportOptions {
        raw_dir: root.join("raw"),
        out_dir: root.join("out/lib"),
        manifest: Some(root.join("import.toml")),
        base: Some(placeholder()),
        contact_sheet: Some(root.join("out/sheet.png")),
        ..ImportOptions::default()
    })
    .unwrap()
}

/// No manifest and no base, graded toward a reference image.
fn bare(root: &Path) -> Report {
    let raw = root.join("raw");
    let put = |name: &str, img: &tektomancer_tactical::Rgba| {
        fixtures::write_png(img, &raw.join(name), &[]);
    };
    put("ground.grass.png", &fixtures::grass_raw(21));
    put("ground.cobbles.png", &fixtures::cobbles_raw((0, 0), 0));
    put("wall.stone.run.png", &fixtures::wall_piece("ew"));
    put("wall.ice.run.png", &fixtures::wall_piece("ew"));
    put("prop.anvil.png", &fixtures::barrel_on_white());
    put("veg.bush.png", &fixtures::bush_with_alpha_shadow());
    std::fs::write(root.join("ref.jpg"), include_bytes!("disc.jpg")).unwrap();
    import(&ImportOptions {
        raw_dir: raw,
        out_dir: root.join("out/lib"),
        reference: Some(root.join("ref.jpg")),
        grade_strength: Some(0.8),
        ..ImportOptions::default()
    })
    .unwrap()
}

#[test]
fn paths_read_alike_on_every_system() {
    let root = Path::new(r"C:\Temp\x1");
    let json = r#""reason": "image C:\\Temp\\x1\\raw\\a.png: no \"alpha\"""#;
    let page = r"image C:\Temp\x1\raw\a.png: no alpha, C:\Temp\x1\ref.jpg at 0.8";
    assert_eq!(
        portable(json, root),
        r#""reason": "image $T/raw/a.png: no \"alpha\"""#
    );
    assert_eq!(
        portable(page, root),
        "image $T/raw/a.png: no alpha, $T/ref.jpg at 0.8"
    );
}

#[test]
fn imported_libraries_and_reports() {
    let (a, b) = (Temp::new(), Temp::new());
    let report = full(&a);
    let got = (
        status(&report, "prop.crate"),
        status(&report, "prop.moon_rock"),
        report.valid(),
    );
    assert_eq!(
        got,
        (Status::Imported, Status::Rejected, true),
        "{}",
        report.to_markdown()
    );
    // The output loads over the placeholders: its own assets win, the rest
    // fall back.
    let mut spec = a.join("out/lib").into_os_string();
    spec.push(":");
    spec.push(placeholder());
    let stack = Library::load_stack(Path::new(&spec)).unwrap();
    let chest = stack.asset("prop.chest").unwrap();
    assert!(chest.provenance.contains("A1111 / sdxl"));
    assert!(stack.asset("prop.anvil").is_some());
    bare(&b);
    let cases = outputs(&a, "full").into_iter().chain(outputs(&b, "bare"));
    golden::check("import", cases);
}
