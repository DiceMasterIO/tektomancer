//! Digests of rendered maps: a changed pixel shows here, with its map.

use crate::{draw, golden, lib, library, opts, parts, placeholder_dir, scenes};
use tektomancer_tactical::catalog::WallRole;
use tektomancer_tactical::layout::TacticalLayout;
use tektomancer_tactical::{layouts, placeholders, Library, RenderOptions, Rgba, Style};

fn case(name: &str, variant: &str, img: Rgba) -> (String, Vec<u8>) {
    (format!("{name}/{variant}"), img.data)
}

fn full(ppsq: u32) -> RenderOptions {
    RenderOptions {
        ppsq,
        grid: true,
        lighting: true,
    }
}

#[test]
fn built_in_layouts() {
    let mut maps = layouts::all();
    maps.extend(layouts::by_name("benchmark"));
    let cases = maps.iter().flat_map(|l| {
        let ungraded = Style { grade: false };
        let flat = tektomancer_tactical::render_with(l, lib(), 7, &opts(16, true), &ungraded);
        // In a world, art is picked by position instead of list order.
        let placed = TacticalLayout {
            origin: Some([77, -5]),
            ..l.clone()
        };
        [
            case(&l.name, "full", draw(l, lib(), full(16))),
            case(&l.name, "plain", draw(l, lib(), opts(16, false))),
            case(&l.name, "placed", draw(&placed, lib(), opts(16, false))),
            case(&l.name, "ungraded", flat.unwrap()),
        ]
    });
    golden::check("layouts", cases);
}

#[test]
fn hand_made_maps() {
    let (house, cave) = (scenes::house(), scenes::cave());
    let highlands = scenes::highlands();
    let tint = scenes::tint(&highlands);
    let whole = [0, 0, 28 * 32, 20 * 32];
    let tinted = tektomancer_tactical::render_region_tinted;
    let tinted = tinted(&highlands, lib(), 7, &full(32), whole, &tint).unwrap();
    let cases = [
        case("highlands", "full", draw(&highlands, lib(), full(32))),
        case("highlands", "tinted", tinted),
        case("house", "full", draw(&house, lib(), full(32))),
        case("house", "8", draw(&house, lib(), full(8))),
        case("house", "128", draw(&house, lib(), full(128))),
        case(
            "house",
            "finishes",
            draw(&house, scenes::varied(), full(32)),
        ),
        case("cave", "full", draw(&cave, lib(), full(32))),
        case("cave", "96", draw(&cave, lib(), opts(96, true))),
        case(
            "thicket",
            "full",
            draw(&scenes::thicket(), scenes::varied(), full(32)),
        ),
    ];
    golden::check("maps", cases);
}

/// Without optional wall pieces, extra texture variants and effect art, the
/// compositor falls back; with partition pieces of its own it uses them.
#[test]
fn thinned_and_extended_libraries() {
    let (mut catalog, images) = parts();
    catalog.assets.retain(|a| {
        let optional = a
            .wall
            .as_ref()
            .is_some_and(|w| !WallRole::REQUIRED.contains(&w.role));
        let edge = a.wall.as_ref().is_some_and(|w| w.role.is_edge());
        let extra = a.ground.is_some() && !a.id.ends_with(".0");
        !(optional && !edge) && !extra && !a.class.is_effect()
    });
    let thin = library((catalog, images));
    let (mut catalog, mut images) = parts();
    let timber = |w: &tektomancer_tactical::catalog::WallPiece| w.kit == "timber";
    let pieces: Vec<_> = (catalog.assets.iter())
        .filter(|a| a.wall.as_ref().is_some_and(timber))
        .cloned()
        .collect();
    for mut a in pieces {
        let mut red = images[&a.id].clone();
        for px in red.data.as_chunks_mut::<4>().0 {
            px[..3].copy_from_slice(&[255, 0, 0]);
        }
        a.id = a.id.replace(".timber.", ".timber_partition.");
        a.wall.as_mut().unwrap().kit = "timber_partition".into();
        images.insert(a.id.clone(), red);
        catalog.assets.push(a);
    }
    let partitioned = library((catalog, images));
    let maps: [(&str, TacticalLayout); 3] = [
        ("house", scenes::house()),
        ("cave", scenes::cave()),
        ("highlands", scenes::highlands()),
    ];
    let libs: [(&str, &Library); 2] = [("thin", &thin), ("partition", &partitioned)];
    let cases = libs.iter().flat_map(|(how, l)| {
        maps.iter()
            .map(move |(name, map)| case(name, how, draw(map, l, full(16))))
    });
    golden::check("libraries", cases);
}

/// The committed files are what `tektomancer tactical placeholders` writes.
#[test]
fn committed_placeholder_library_matches_the_generator() {
    let dir = placeholder_dir();
    let lib = Library::load(&dir).unwrap();
    let (catalog, images) = placeholders::generate(placeholders::DEFAULT_SEED);
    assert_eq!(lib.catalog, catalog);
    for (id, img) in &images {
        assert!(lib.image(id) == Some(img), "{id}");
    }
    let out = crate::temp::Temp::new();
    placeholders::write(&out, placeholders::DEFAULT_SEED).unwrap();
    for file in ["catalog.json", "props/prop.barrel.png"] {
        let read = |d: &std::path::Path| std::fs::read(d.join(file)).unwrap();
        assert_eq!(read(&out), read(&dir), "{file}");
    }
}
