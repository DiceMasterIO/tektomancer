//! Seams of the overlay and of tile labels: however an image is cut, the
//! pixels are the same.

use crate::{overlay_input, SYN};
use tektomancer_settle::canvas::Canvas;
use tektomancer_settle::gazetteer::GazetteerFile;
use tektomancer_settle::render::band::{BandLayer, SocietyBandOverlay};
use tektomancer_settle::render::tilelabels::Labeler;

/// The window at `at`, painted over a grey that depends on position.
fn window(o: &SocietyBandOverlay, (w, h): (usize, usize), at: (usize, usize)) -> Vec<u8> {
    let grey = |i: usize| 90 + ((at.0 + i % w) * 7 + (at.1 + i / w) * 13) % 60;
    let rgb = (0..w * h).flat_map(|i| [grey(i) as u8; 3]).collect();
    let mut c = Canvas {
        width: w,
        height: h,
        rgb,
    };
    o.paint_window(&mut c, at);
    c.rgb
}

/// Row `y` of the `w × h` block at `at` inside an image `wide` pixels across.
fn row(rgb: &[u8], wide: usize, (x, y): (usize, usize), w: usize) -> &[u8] {
    &rgb[(y * wide + x) * 3..(y * wide + x + w) * 3]
}

#[test]
fn overlay_windows_and_bands_join_without_seams() {
    use tektomancer_render::BandOverlay;
    for layer in [BandLayer::Society, BandLayer::Political] {
        // 8.3 m a pixel, where dashed paths show, and an overview level.
        for (width, at) in [(7680, (2500, 2000)), (1280, (0, 0))] {
            let o = SocietyBandOverlay::with_layer(overlay_input(), width, width * 3 / 4, layer);
            let o = o.unwrap();
            let (w, h) = (600, 300);
            let whole = window(&o, (w, h), at);
            for (cx, cy) in [(256, 256), (1, 299), (377, 150)] {
                for (x, y, pw, ph) in [
                    (0, 0, cx, cy),
                    (cx, 0, w - cx, cy),
                    (0, cy, cx, h - cy),
                    (cx, cy, w - cx, h - cy),
                ] {
                    let part = window(&o, (pw, ph), (at.0 + x, at.1 + y));
                    for r in 0..ph {
                        let want = row(&whole, w, (x, y + r), pw);
                        assert_eq!(row(&part, pw, (0, r), pw), want, "{layer:?} {width}");
                    }
                }
            }
        }
        let o = SocietyBandOverlay::with_layer(overlay_input(), 640, 480, layer).unwrap();
        let mut banded = vec![120; 640 * 480 * 3];
        let mut whole = Canvas {
            width: 640,
            height: 480,
            rgb: banded.clone(),
        };
        o.paint_window(&mut whole, (0, 0));
        for (from, to) in [(0, 1), (1, 77), (77, 300), (300, 480)] {
            let rows = &mut banded[from * 1920..to * 1920];
            o.paint(from as u32, rows, 640).unwrap();
        }
        assert!(banded == whole.rgb, "{layer:?}");
    }
}

#[test]
fn labels_join_across_tile_edges() {
    let soc = overlay_input();
    let file: &GazetteerFile = soc.gazetteer.as_ref().unwrap();
    let towns = &SYN.society.settlements;
    let labels = Labeler::new(file, towns, [64_000.0, 48_000.0], 64_000.0).unwrap();
    let level = labels.level(4);
    let draw = |(x, y): (usize, usize), size: usize| {
        let mut rgba = [90, 120, 90, 255].repeat(size * size);
        labels.draw_rgba(&level, (x as i64, y as i64), (size, size), &mut rgba);
        rgba
    };
    let whole = draw((0, 0), 2048);
    assert!(whole.chunks(4).any(|p| p != [90, 120, 90, 255]));
    for ty in 0..8 {
        for tx in 0..8 {
            let tile = draw((tx * 256, ty * 256), 256);
            for r in 0..256 {
                let from = ((ty * 256 + r) * 2048 + tx * 256) * 4;
                assert_eq!(
                    &tile[r * 1024..(r + 1) * 1024],
                    &whole[from..from + 1024],
                    "{tx},{ty}"
                );
            }
        }
    }
}
