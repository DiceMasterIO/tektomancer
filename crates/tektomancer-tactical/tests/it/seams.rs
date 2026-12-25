//! What must hold of any render: tiles and world windows join, and neither
//! the thread count nor the order of a layout's lists matters.

use crate::{draw, lib, opts, scenes};
use tektomancer_tactical::layout::TacticalLayout;
use tektomancer_tactical::{render_region, render_region_tinted, Library, Rgba};

/// The pixels `[x, y, w, h]` of `img`.
fn crop(img: &Rgba, [x, y, w, h]: [u32; 4]) -> Vec<u8> {
    let row = |r: u32| {
        let at = ((y + r) * img.width + x) as usize * 4;
        &img.data[at..at + w as usize * 4]
    };
    (0..h).flat_map(row).copied().collect()
}

#[test]
fn region_renders_equal_crops_of_the_whole() {
    let o = opts(32, true);
    for (l, lib) in [
        (scenes::house(), lib()),
        (scenes::highlands(), lib()),
        (scenes::thicket(), scenes::varied()),
    ] {
        let whole = draw(&l, lib, o);
        let (w, h) = (whole.width, whole.height);
        for region in [
            [32, 64, 96, 64],
            [101, 7, 141, 233],
            [w - 140, h - 30, 140, 30],
        ] {
            let tile = render_region(&l, lib, 7, &o, region).unwrap();
            assert!(tile.data == crop(&whole, region), "{} {region:?}", l.name);
        }
    }
    let l = scenes::highlands();
    let tint = scenes::tint(&l);
    let tinted = |r| render_region_tinted(&l, lib(), 7, &o, r, &tint).unwrap();
    let region = [203, 301, 170, 99];
    assert!(tinted(region).data == crop(&tinted([0, 0, 28 * 32, 20 * 32]), region));
}

/// Columns `x0..x0 + 24` of `l` as a world window, its lists reversed.
fn window(l: &TacticalLayout, x0: u32) -> TacticalLayout {
    let mut out = TacticalLayout::new("window", 24, l.height, "grass");
    let [ox, oy] = l.origin.unwrap_or([1000, -40]);
    out.origin = Some([ox + i64::from(x0), oy]);
    for y in 0..l.height {
        for x in 0..24 {
            let from = l.square(i64::from(x0 + x).min(i64::from(l.width) - 1), y.into());
            *out.square_mut(x, y).unwrap() = from.clone();
        }
    }
    let inside = |x: f32| (x0 as f32..(x0 + 24) as f32).contains(&x);
    for p in l.placements.iter().rev().filter(|p| inside(p.x)) {
        let mut p = p.clone();
        p.x -= x0 as f32;
        out.placements.push(p);
    }
    for s in l.walls.iter().rev().filter(|s| inside(s.x as f32)) {
        let mut s = s.clone();
        s.x -= x0;
        out.walls.push(s);
    }
    out
}

/// World column 18 is column 18 of one window and 6 of the next: six squares
/// from both inner edges, so both see the same neighbourhood.
fn joins(l: &TacticalLayout, lib: &Library) -> bool {
    let o = opts(16, false);
    let a = draw(&window(l, 0), lib, o);
    let b = draw(&window(l, 12), lib, o);
    crop(&a, [18 * 16, 0, 16, a.height]) == crop(&b, [6 * 16, 0, 16, b.height])
}

#[test]
fn overlapping_world_windows_join() {
    let mut wide = scenes::highlands();
    // Placements keep to their own square, clear of the windows' edges.
    wide.placements.clear();
    let mut thicket = scenes::thicket();
    thicket.placements.retain(|p| p.rotation == 0 && !p.mirror);
    assert!(joins(&wide, lib()), "ground, water and height");
    assert!(joins(&thicket, scenes::varied()), "takes, poses and walls");
}

#[test]
fn thread_count_does_not_change_a_render() {
    let l = scenes::highlands();
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build();
    let alone = one.unwrap().install(|| draw(&l, lib(), opts(32, true)));
    assert!(alone == draw(&l, lib(), opts(32, true)));
}
