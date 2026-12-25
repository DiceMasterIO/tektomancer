//! Grassy and wet vegetated ground: grass, meadow, pasture, scrub, heath,
//! moss, marsh and reed beds.

use super::kit::{anywhere, base, ramp, shade_of, Brush, Clump, Palette};
use super::Tex;
use crate::placeholders::brush::Tile;
use crate::placeholders::paint::tone;

const GRASS: Palette = [[54, 76, 32], [96, 118, 48], [150, 156, 72]];
const DRY: Palette = [[104, 96, 56], [146, 136, 78], [190, 176, 114]];
const SOIL: Palette = [[86, 68, 46], [118, 96, 66], [150, 128, 92]];

/// Grass: olive patches, grass tufts in three tones, a few tiny flowers.
pub fn grass(t: &Tex) -> Tile {
    let mut b = Brush::new(t, base(t, &GRASS, 3), 0x6A55);
    let lush = |x: f32, y: f32| t.noise(9, x, y, 4, 2) > 0.45;
    b.dabs(90, (6.0, 14.0), &GRASS, (0.2, 0.4), &anywhere);
    b.dabs(12, (4.0, 8.0), &SOIL, (0.25, 0.45), &|x, y| !lush(x, y));
    b.tufts(
        420,
        Clump((4, 7), (4.0, 9.0), 1.3),
        &GRASS,
        (0.0, 0.4),
        &anywhere,
    );
    b.tufts(
        360,
        Clump((3, 6), (3.0, 7.0), 1.1),
        &GRASS,
        (0.3, 0.75),
        &anywhere,
    );
    b.tufts(
        200,
        Clump((2, 4), (2.0, 5.0), 0.9),
        &GRASS,
        (0.7, 1.0),
        &lush,
    );
    b.flowers(10, &[[232, 228, 206], [232, 206, 90]], 1.3);
    b.tile
}

/// Meadow: taller, sunnier grass thick with wildflowers.
pub fn meadow(t: &Tex) -> Tile {
    const P: Palette = [[70, 96, 38], [122, 142, 58], [180, 182, 94]];
    let mut b = Brush::new(t, base(t, &P, 3), 0x3EAD);
    b.dabs(80, (7.0, 15.0), &P, (0.2, 0.4), &anywhere);
    b.tufts(
        380,
        Clump((5, 8), (6.0, 12.0), 1.3),
        &P,
        (0.0, 0.5),
        &anywhere,
    );
    b.tufts(
        300,
        Clump((4, 7), (5.0, 10.0), 1.1),
        &P,
        (0.45, 1.0),
        &anywhere,
    );
    b.flowers(
        70,
        &[
            [236, 232, 214],
            [240, 206, 72],
            [168, 120, 190],
            [224, 128, 140],
            [236, 232, 214],
        ],
        1.6,
    );
    b.tile
}

/// Pasture: short, even, grazed grass with clover and small bare spots.
pub fn pasture(t: &Tex) -> Tile {
    const P: Palette = [[70, 98, 42], [106, 130, 56], [148, 162, 82]];
    let mut b = Brush::new(t, base(t, &P, 4), 0x9A57);
    b.dabs(120, (4.0, 10.0), &P, (0.2, 0.45), &anywhere);
    b.dabs(6, (3.0, 7.0), &SOIL, (0.35, 0.6), &anywhere);
    b.tufts(
        700,
        Clump((3, 5), (2.0, 4.5), 1.0),
        &P,
        (0.0, 1.0),
        &anywhere,
    );
    b.dabs(
        50,
        (1.5, 2.6),
        &[[86, 124, 60], [112, 146, 70], [130, 160, 84]],
        (0.8, 1.0),
        &anywhere,
    );
    b.flowers(16, &[[238, 236, 222]], 1.1);
    b.tile
}

/// Scrub: dry grass over bare soil with low dark bushes.
pub fn scrub(t: &Tex) -> Tile {
    let mut b = Brush::new(t, base(t, &DRY, 3), 0x5C2B);
    b.dabs(40, (6.0, 13.0), &SOIL, (0.3, 0.55), &anywhere);
    b.tufts(
        200,
        Clump((4, 7), (4.0, 9.0), 1.1),
        &DRY,
        (0.0, 1.0),
        &anywhere,
    );
    const BUSH: Palette = [[44, 58, 32], [68, 84, 44], [102, 116, 60]];
    let bushy = |x: f32, y: f32| t.noise(11, x, y, 4, 2) > 0.52;
    for _ in 0..t.n(26) {
        let c = b.spot_where(&bushy);
        for (r, tn) in [(7.0, 0.0), (5.0, 0.5), (2.5, 1.0)] {
            let col = ramp(&BUSH, tn);
            let o = (c.0 - r * 0.2 * t.k, c.1 - r * 0.2 * t.k);
            b.tile.dab(
                o,
                r * t.k * b.rng.range(0.8, 1.2),
                col,
                0.95,
                b.rng.next_u64(),
            );
        }
    }
    b.tufts(
        60,
        Clump((3, 5), (3.0, 6.0), 0.9),
        &DRY,
        (0.6, 1.0),
        &anywhere,
    );
    b.tile
}

/// Heath: peaty ground covered in low heather and wiry grass.
pub fn heath(t: &Tex) -> Tile {
    const P: Palette = [[66, 58, 42], [98, 88, 58], [132, 120, 80]];
    const HEATHER: Palette = [[92, 56, 84], [138, 86, 124], [182, 128, 164]];
    const WIRY: Palette = [[70, 84, 44], [104, 112, 62], [140, 142, 86]];
    let mut b = Brush::new(t, base(t, &P, 3), 0x4EA7);
    b.tufts(
        160,
        Clump((4, 6), (3.0, 7.0), 1.0),
        &WIRY,
        (0.0, 1.0),
        &anywhere,
    );
    let bloom = |x: f32, y: f32| t.noise(13, x, y, 5, 2) > 0.46;
    for _ in 0..t.n(170) {
        let c = b.spot_where(&bloom);
        for i in 0..5 {
            let (dx, dy) = b.rng.dir();
            let r = b.rng.range(1.2, 2.4) * t.k;
            let p = (c.0 + dx * 3.0 * t.k, c.1 + dy * 3.0 * t.k);
            let col = shade_of(&HEATHER, &mut b.rng, 0.1 * i as f32, 0.5 + 0.1 * i as f32);
            b.tile.dab(p, r, col, 0.95, b.rng.next_u64());
        }
    }
    b.tile
}

/// Moss: lumpy cushions in rich greens with bright tips.
pub fn moss(t: &Tex) -> Tile {
    const P: Palette = [[44, 70, 26], [82, 116, 38], [140, 170, 66]];
    let mut b = Brush::new(t, base(t, &P, 4), 0x3055);
    for pass in 0..3 {
        let lo = pass as f32 * 0.3;
        for _ in 0..t.n(260) {
            let c = b.spot();
            let r = b.rng.range(3.0, 7.0) * t.k * (1.0 - 0.25 * pass as f32);
            let col = shade_of(&P, &mut b.rng, lo, lo + 0.4);
            b.tile.dab(c, r, col, 0.9, b.rng.next_u64());
            let hi = (c.0 - r * 0.3, c.1 - r * 0.3);
            b.tile
                .dab(hi, r * 0.45, tone(col, 1.16), 0.6, b.rng.next_u64());
        }
    }
    b.dabs(
        80,
        (0.8, 1.4),
        &[[170, 190, 90], [190, 200, 110], [150, 176, 80]],
        (0.9, 1.0),
        &anywhere,
    );
    b.tile
}

/// Marsh: sodden green-brown ground, dark pools and tussocks of rushes.
pub fn marsh(t: &Tex) -> Tile {
    const P: Palette = [[62, 70, 40], [88, 96, 56], [118, 124, 78]];
    const RUSH: Palette = [[62, 84, 40], [100, 118, 56], [146, 150, 84]];
    const MUD: Palette = [[56, 52, 38], [74, 68, 48], [92, 86, 60]];
    let mut b = Brush::new(t, base(t, &P, 3), 0x3A25);
    // Sodden patches: darker, glossier mud between the tussocks.
    let wet = |x: f32, y: f32| t.noise(21, x, y, 5, 3) > 0.56;
    b.dabs(90, (3.0, 8.0), &MUD, (0.35, 0.6), &wet);
    for _ in 0..t.n(50) {
        let c = b.spot_where(&wet);
        let l = b.rng.range(2.0, 5.0) * t.k;
        b.tile.stroke(
            c,
            (c.0 + l, c.1 - l * 0.3),
            0.6 * t.k,
            0.3 * t.k,
            [132, 144, 128],
            0.45,
        );
    }
    b.tufts(
        320,
        Clump((5, 9), (5.0, 11.0), 1.1),
        &RUSH,
        (0.0, 1.0),
        &anywhere,
    );
    b.tile
}

/// Reed bed: a dense stand of reeds over dark water.
pub fn reed_bed(t: &Tex) -> Tile {
    const P: Palette = [[34, 48, 42], [52, 68, 54], [76, 92, 70]];
    const REED: Palette = [[74, 92, 42], [124, 134, 64], [180, 172, 104]];
    let mut b = Brush::new(t, base(t, &P, 3), 0x2EED);
    b.tufts(
        170,
        Clump((7, 12), (9.0, 18.0), 1.2),
        &REED,
        (0.0, 0.6),
        &anywhere,
    );
    b.tufts(
        120,
        Clump((5, 9), (8.0, 15.0), 1.0),
        &REED,
        (0.4, 1.0),
        &anywhere,
    );
    b.strokes(
        30,
        (2.0, 4.0),
        (1.3, 1.9),
        &[[92, 60, 34], [112, 74, 42], [130, 90, 54]],
        (0.9, 1.0),
    );
    b.tile
}
