//! Digests of whole outputs: files, pages, overlays, labels and lists.

use crate::temp::Temp;
use crate::{golden, overlay_input, params, settle, unstamped, world, SYN};
use std::collections::BTreeMap;
use tektomancer_settle::canvas::Canvas;
use tektomancer_settle::gazetteer::{list, Filter, GazetteerFile};
use tektomancer_settle::render::band::{BandLayer, SocietyBandOverlay};
use tektomancer_settle::render::palette::Palette;
use tektomancer_settle::render::tilelabels::Labeler;
use tektomancer_settle::render::{self, PageOptions, PageStyle};

type Cases = Vec<(String, Vec<u8>)>;

fn page(full: bool, style: PageStyle) -> PageOptions {
    PageOptions { full, style }
}

/// What `tektomancer settle` writes and draws for the generated world.
#[test]
fn generated_world() {
    let plain = world::plain();
    let dir = Temp::new();
    for file in world::files(plain) {
        let to = dir.join(file.strip_prefix(plain).unwrap());
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(&file, to).unwrap();
    }
    let budget = tektomancer_settle::grid::MEMORY_BUDGET;
    let (society, out) = tektomancer_settle::generate(&dir, budget).unwrap();
    crate::rules::micro_realms(&society);
    let mut cases = Cases::new();
    for path in world::files(&out) {
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        let bytes = unstamped(&name, &std::fs::read(&path).unwrap());
        cases.push((name, bytes));
    }
    let png = dir.join("page.png");
    render::render_with(&dir, &png, 512, PageOptions::default()).unwrap();
    cases.push(("page.png".to_owned(), std::fs::read(png).unwrap()));
    golden::check("generated", cases);
}

#[test]
fn synthetic_worlds() {
    let mut cases = Cases::new();
    let mut add = |label: &str, files: &[(&str, Vec<u8>)]| {
        for (name, bytes) in files {
            cases.push((format!("{label}/{name}"), unstamped(name, bytes)));
        }
    };
    add("seed42-d15", &SYN.files);
    for (seed, density) in [(7, 15), (3, 1), (11, 40)] {
        add(
            &format!("seed{seed}-d{density}"),
            &settle(params(seed, density)).files,
        );
    }
    golden::check("synthetic", cases);
}

fn grey(width: usize, height: usize) -> Canvas {
    Canvas {
        width,
        height,
        rgb: vec![128; width * height * 3],
    }
}

#[test]
fn overlay_pages_and_windows() {
    let soc = overlay_input();
    let mut cases = Cases::new();
    for (name, options) in [
        ("political", page(false, PageStyle::Political)),
        ("political-full", page(true, PageStyle::Political)),
        ("classic", page(false, PageStyle::Classic)),
    ] {
        let mut c = grey(1280, 960);
        render::draw_with(&mut c, &soc, 42, options).unwrap();
        let size = format!("{name} {}x{}", c.width, c.height);
        cases.push((size, c.rgb));
    }
    let widths = [320, 1280, 7680];
    for layer in [BandLayer::Society, BandLayer::Political] {
        for width in widths {
            let soc = overlay_input();
            let o = SocietyBandOverlay::with_layer(soc, width, width * 3 / 4, layer).unwrap();
            let mut c = grey(1100.min(width as usize), 300.min(width as usize));
            let origin = if width > 2000 { (2500, 2000) } else { (0, 0) };
            o.paint_window(&mut c, origin);
            cases.push((format!("band {layer:?} {width}"), c.rgb));
        }
    }
    golden::check("overlay", cases);
}

#[test]
fn labels_and_lists() {
    let soc = overlay_input();
    let file: &GazetteerFile = soc.gazetteer.as_ref().unwrap();
    let settlements = &soc.settlements.settlements;
    let mut cases = Cases::new();
    let features = list(file, settlements, &Filter::default());
    let json = serde_json::to_vec(&features).unwrap();
    cases.push(("list".to_owned(), json));
    let world_m = [64_000.0, 48_000.0];
    let labels = Labeler::new(file, settlements, world_m, world_m[0]).unwrap();
    let window = |level: &_, size: usize| {
        let mut rgba = [90, 120, 90, 255].repeat(size * size);
        let at = 128 * (size as i64 / 256);
        labels.draw_rgba(level, (at, at), (size, size), &mut rgba);
        rgba
    };
    for z in [0, 2, 3, 4, 5, 6] {
        cases.push((format!("zoom {z}"), window(&labels.level(z), 1024)));
    }
    let export = labels.level_for_width(2048);
    cases.push(("export 2048".to_owned(), window(&export, 1024)));
    golden::check("labels", cases);
}

/// Realm colours for grids of 1 to 48 realms, four to a row.
#[test]
fn realm_palettes() {
    let cases = (1..=48_u64).map(|n| {
        let graph: BTreeMap<u64, Vec<u64>> = (1..=n)
            .map(|id| {
                let beside = |o: &u64| {
                    let (a, b) = (id - 1, o - 1);
                    (a / 4 == b / 4 && a.abs_diff(b) == 1) || a.abs_diff(b) == 4
                };
                (id, (1..=n).filter(beside).collect())
            })
            .collect();
        let ids: Vec<u64> = graph.keys().copied().collect();
        let palette = Palette::assign(&ids, &graph);
        let colours: Vec<[u8; 3]> = ids.iter().map(|&id| palette.colour(id)).collect();
        let distinct: std::collections::BTreeSet<_> = colours.iter().collect();
        assert_eq!(distinct.len(), ids.len(), "{n} realms share a colour");
        if n <= 16 {
            for (a, neighbours) in &graph {
                for b in neighbours {
                    let (x, y) = (palette.colour(*a), palette.colour(*b));
                    let gap: u32 = (0..3).map(|k| u32::from(x[k].abs_diff(y[k]))).sum();
                    assert!(gap >= 90, "{n} realms: {a} and {b} look alike");
                }
            }
        }
        (format!("{n} realms"), colours.concat())
    });
    golden::check("palettes", cases);
}
