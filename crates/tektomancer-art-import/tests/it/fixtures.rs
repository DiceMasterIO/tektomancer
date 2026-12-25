//! Synthetic "raw AI" images: the defects real generator output has, made
//! in code.

use std::path::Path;
use tektomancer_tactical::noise::hash2;
use tektomancer_tactical::Rgba;

fn grain(seed: u64, x: u32, y: u32, amp: u32) -> i32 {
    (hash2(seed, i64::from(x), i64::from(y)) % u64::from(2 * amp + 1)) as i32 - amp as i32
}

/// An opaque pixel of `rgb` shifted by `n`.
fn tone(rgb: [i32; 3], n: i32) -> [u8; 4] {
    let [r, g, b] = rgb.map(|v| (v + n).clamp(0, 255) as u8);
    [r, g, b, 255]
}

/// A `w × h` image of `at(x, y)`.
fn image(w: u32, h: u32, at: impl Fn(u32, u32) -> [u8; 4]) -> Rgba {
    let mut img = Rgba::new(w, h);
    for y in 0..h {
        for x in 0..w {
            img.set(x, y, at(x, y));
        }
    }
    img
}

fn far(x: u32, y: u32, (cx, cy): (i32, i32)) -> f32 {
    ((x as i32 - cx) as f32).hypot((y as i32 - cy) as f32)
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn shade(p: [u8; 4], k: f32) -> [u8; 4] {
    let [r, g, b] = [p[0], p[1], p[2]].map(|c| (f32::from(c) * k) as u8);
    [r, g, b, 255]
}

/// The off-white backdrop of "on a white background" prompts.
fn white(x: u32, y: u32) -> [u8; 4] {
    tone([246, 245, 241], grain(1, x, y, 2))
}

/// A barrel on white with a soft drop shadow falling SE and a pale halo.
pub fn barrel_on_white() -> Rgba {
    let (c, r) = ((290, 250), 150.0);
    image(620, 540, |x, y| {
        let d = far(x, y, c);
        let shadow = 1.0 - 0.5 * (1.0 - smooth((far(x, y, (345, 298)) - r * 0.85) / 40.0));
        let under = shade(white(x, y), shadow);
        if d < r - 4.0 {
            let lit = 1.0 - 0.35 * ((x as i32 - 290 + y as i32 - 250) as f32) / (2.0 * r);
            let stave = if (x.abs_diff(290) / 18).is_multiple_of(2) {
                12
            } else {
                -8
            };
            let hoop = if (d - r * 0.55).abs() < 6.0 { -50 } else { 0 };
            let base = [138.0, 88.0, 46.0].map(|c: f32| (c * lit) as i32);
            tone(base, grain(2, x, y, 6) + stave + hoop)
        } else if d < r {
            [40, 28, 18, 255]
        } else if d < r + 8.0 {
            let t = 0.45 * (1.0 - (d - r) / 8.0);
            let glow = [255.0, 248.0, 200.0];
            let [a, b, c] =
                std::array::from_fn(|i| (f32::from(under[i]) * (1.0 - t) + glow[i] * t) as u8);
            [a, b, c, 255]
        } else {
            under
        }
    })
}

/// A bush already on alpha, with a soft grey shadow baked in, falling SE.
pub fn bush_with_alpha_shadow() -> Rgba {
    image(400, 400, |x, y| {
        if far(x, y, (180, 180)) < 110.0 + grain(5, x / 9, y / 9, 8) as f32 {
            let n = grain(6, x, y, 14);
            let [r, g, _, a] = tone([58, 112, 44], n);
            [r, g, (44 + n / 2) as u8, a]
        } else {
            let a = 0.55 * (1.0 - smooth((far(x, y, (225, 220)) - 88.0) / 35.0));
            if a > 0.01 {
                [30, 30, 32, (a * 255.0) as u8]
            } else {
                [0; 4]
            }
        }
    })
}

/// A non-tileable grass photo: a diagonal gradient with tufts.
pub fn grass_raw(seed: u64) -> Rgba {
    image(700, 500, |x, y| {
        let ramp = (x * 50 / 700 + y * 30 / 500) as i32;
        let n = grain(seed, x, y, 18) + grain(seed + 1, x / 3, y / 5, 10);
        tone([62 + ramp + n / 2, 104 + ramp + n, 40 + n / 3], 0)
    })
}

/// Cobbles in a running bond; `shift` rolls the layout.
pub fn cobbles_raw(shift: (u32, u32), tint: i32) -> Rgba {
    image(600, 600, |x, y| {
        let (xx, yy) = ((x + shift.0) % 600, (y + shift.1) % 600);
        let grout = yy % 50 < 7 || (xx + yy / 50 % 2 * 37) % 75 < 7;
        let n = grain(9 + tint as u64, x, y, 10);
        let v = if grout { 70 + n / 2 } else { 150 + tint + n };
        tone([v, v - 8, v - 22], 0)
    })
}

/// A small crate on a grey studio backdrop.
pub fn crate_on_grey() -> Rgba {
    image(300, 300, |x, y| {
        let inside = |v: u32, lo, hi| (lo..hi).contains(&v);
        if !(inside(x, 70, 230) && inside(y, 70, 230)) {
            return [128, 128, 130, 255];
        }
        let plank = if (y / 20) % 2 == 0 { 10 } else { -10 };
        let edge = if inside(x, 78, 222) && inside(y, 78, 222) {
            0
        } else {
            -60
        };
        tone([170, 126, 74], grain(13, x, y, 6) + plank + edge)
    })
}

/// Arms of stone from the centre of a white square: `e`, `s`, `w`, `n`.
pub fn wall_piece(arms: &str) -> Rgba {
    image(400, 400, |x, y| {
        let across = |v: u32| v.abs_diff(200) < 48;
        let inside = arms.chars().any(|a| match a {
            'e' => x >= 152 && across(y),
            'w' => x <= 248 && across(y),
            's' => y >= 152 && across(x),
            _ => y <= 248 && across(x),
        });
        if inside {
            tone([128, 124, 112], grain(11, x, y, 12))
        } else {
            white(x, y)
        }
    })
}

/// A canopy on white with sky-white gaps and a thin crack between leaves.
pub fn canopy_on_white() -> Rgba {
    image(240, 240, |x, y| {
        let gaps = [
            (100, 95, 5.0),
            (140, 110, 4.0),
            (115, 140, 6.0),
            (150, 145, 3.0),
        ];
        let gap = gaps.iter().any(|&(cx, cy, r)| far(x, y, (cx, cy)) <= r);
        let crack = (126..=158).contains(&x) && (80..=81).contains(&y);
        if far(x, y, (120, 120)) > 80.0 || gap || crack {
            return white(x, y);
        }
        let n = grain(7, x, y, 22);
        let [r, g, _, a] = tone([70, 112, 38], n);
        [r, g, (38 + n / 2) as u8, a]
    })
}

/// A pale sheet with a brown hem: its interior is the backdrop colour.
pub fn sheet_on_white() -> Rgba {
    image(240, 240, |x, y| {
        let sheet = (40..200).contains(&x) && (60..180).contains(&y);
        let hem = !(44..196).contains(&x) || !(64..176).contains(&y);
        if sheet && hem {
            tone([120, 90, 60], grain(3, x, y, 8))
        } else {
            white(x, y)
        }
    })
}

/// A soft cloud; `alpha` false makes it opaque, `black` fades to black.
pub fn cloud(side: u32, alpha: bool, black: bool) -> Rgba {
    image(side, side, |x, y| {
        let (dx, dy) = (x as f32 / side as f32 - 0.5, y as f32 / side as f32 - 0.5);
        let mut v = (1.0 - (dx * dx + dy * dy).sqrt() * 1.8).clamp(0.0, 1.0);
        if !black {
            v = 0.25 + 0.75 * v;
        }
        let c = (v * 240.0) as u8;
        let a = if alpha { (v * 230.0) as u8 + 10 } else { 255 };
        [c, c / 2 + 10, 20, a]
    })
}

/// A grey stone on white with a flat shadow offset by `(dx, dy)`, feathered
/// over `soft` pixels.
pub fn stone_with_shadow((dx, dy): (i32, i32), soft: f32) -> Rgba {
    image(120, 120, |x, y| {
        if far(x, y, (60, 60)) < 30.0 {
            tone([120, 120, 114], grain(5, x, y, 12))
        } else {
            let k = smooth((far(x, y, (60 + dx, 60 + dy)) - 30.0) / soft);
            shade(white(x, y), 0.6 + 0.4 * k)
        }
    })
}

/// A cut-out already on alpha, with specks, haze and a pale fringe.
pub fn dirty_cutout(w: u32, h: u32) -> Rgba {
    let c = (w as i32 / 2, h as i32 / 2);
    let r = (w.min(h) / 3) as f32;
    image(w, h, |x, y| {
        if far(x, y, (8, 8)) < 2.0 {
            [0, 0, 0, 255]
        } else if far(x, y, (w as i32 - 14, 14)) < 10.0 {
            [200, 200, 160, 40]
        } else if far(x, y, c) < r {
            [90, 60, 30, 255]
        } else if far(x, y, c) < r + 2.0 {
            [250, 250, 250, 150]
        } else {
            [0; 4]
        }
    })
}

/// Writes an RGBA PNG with optional text chunks.
pub fn write_png(img: &Rgba, path: &Path, text: &[(&str, &str)]) {
    encode(img, path, text, png::ColorType::Rgba, &img.data);
}

/// Writes a PNG with no alpha channel, like most generator output.
pub fn write_rgb_png(img: &Rgba, path: &Path) {
    let rgb: Vec<u8> = img
        .pixels()
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    encode(img, path, &[], png::ColorType::Rgb, &rgb);
}

fn encode(img: &Rgba, path: &Path, text: &[(&str, &str)], colour: png::ColorType, data: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = std::fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(file, img.width, img.height);
    enc.set_color(colour);
    enc.set_depth(png::BitDepth::Eight);
    for (k, v) in text {
        enc.add_text_chunk((*k).into(), (*v).into()).unwrap();
    }
    enc.write_header().unwrap().write_image_data(data).unwrap();
}

/// The ComfyUI `prompt` graph a real export carries.
pub const COMFY_GRAPH: &str = r#"{
  "3": {"class_type": "KSampler", "inputs": {"seed": 4242, "steps": 4}},
  "4": {"class_type": "UNETLoader", "inputs": {"unet_name": "flux1-schnell.safetensors"}},
  "6": {"class_type": "CLIPTextEncode", "inputs": {"text": "top-down wooden crate, game asset, flat even lighting, no shadow"}}
}"#;

/// A manifest for the raw set.
pub const MANIFEST: &str = r##"
[library]
name = "synthetic-ai"
version = "0.0.1"
licence = "CC0-1.0"
tool = "ComfyUI"
author = "tektomancer tests"

[grade]
palette = ["#6f7f4a", "#8c7656", "#5c6650", "#a39a80"]
strength = 0.3

[[asset]]
file = "ComfyUI_00002_.png"
id = "prop.crate"

[[asset]]
id = "prop.barrel"
prompt = "top-down oak barrel with iron hoops, game asset"
seed = 77
"##;

/// A `bw × bh` brown block centred on a clear `w × h` frame.
fn block(w: u32, h: u32, bw: u32, bh: u32) -> Rgba {
    image(w, h, |x, y| {
        let inside = |v: u32, side, b| (side - b) / 2 <= v && v < (side + b) / 2;
        if inside(x, w, bw) && inside(y, h, bh) {
            tone([110, 78, 44], grain(17, x, y, 14))
        } else {
            [0; 4]
        }
    })
}

const MORE: &str = r#"
[[asset]]
id = "prop.chest"
footprint = [2, 1]
height_ft = 4
cover = "three_quarters"
blocks_sight = true
blocks_movement = false
difficult_terrain = true
tags = { function = ["inn"], free = ["craft:smith"] }
shadow = "keep"
licence = "MIT"
tool = "A1111"
model = "sdxl"
rot_free = true

[[asset]]
id = "prop.moon_rock"
tags = { biome = ["moon"] }

[[asset]]
id = "prop.linen"
holes = "clear"

[[asset]]
id = "veg.tree_oak"
holes = "keep"
fixed_pose = true

[[asset]]
id = "ground.flagstone"
structured = true
footprint = [2, 2]

[[asset]]
id = "effect.fog"
alpha = "luminance"

[[asset]]
id = "prop.banner"
layer = "floor"
"#;

/// The raw set: every kind of defect, and a few files that cannot be
/// imported.
#[rustfmt::skip]
pub fn write_everything(raw: &Path) -> String {
    let png = |name: &str, img: Rgba| write_png(&img, &raw.join(name), &[]);
    let rgb = |name: &str, img: Rgba| write_rgb_png(&img, &raw.join(name));
    for (name, arms) in [
        ("stone.run", "ew"), ("stone.door", "ns"), ("stone.tee", "nes"), ("stone.cross", "nesw"),
        ("stone.end", "s"), ("stone.post", "ew"), ("stone.window", "e"), ("stone.corner__take1", "nw"),
        ("timber.corner", "nesw"), ("timber_partition.run", "ew"), ("timber_partition.corner", "es"),
        ("timber_partition.tee", "esw"), ("timber_partition.cross", "nesw"), ("timber_partition.end", "e"),
    ] {
        png(&format!("walls/wall.{name}.png"), wall_piece(arms));
    }
    rgb("props/prop.barrel__comfy_00007_.png", barrel_on_white());
    png("vegetation/veg.bush.png", bush_with_alpha_shadow());
    rgb("ground/ground.grass.a.png", grass_raw(21));
    rgb("ground/ground.grass.b.png", grass_raw(22));
    rgb("ground/ground.cobbles.a.png", cobbles_raw((0, 0), 0));
    rgb("ground/ground.cobbles.b.png", cobbles_raw((41, 23), 18));
    rgb("ground.flagstone.a.png", cobbles_raw((0, 0), 0));
    rgb("ground.flagstone.b.png", grass_raw(4));
    rgb("water.water_deep.png", grass_raw(31));
    let graph = [("prompt", COMFY_GRAPH)];
    write_png(&crate_on_grey(), &raw.join("ComfyUI_00002_.png"), &graph);
    let a1111 = "a stool\nNegative prompt: x\nSteps: 20, Seed: 42, Model: sdxl_base";
    write_png(&crate_on_grey(), &raw.join("prop.stool.png"), &[("parameters", a1111)]);
    rgb("ComfyUI_00001_.png", crate_on_grey());
    rgb("props/prop.anvill.png", crate_on_grey());
    rgb("props/prop.crate.png", crate_on_grey());
    // Its manifest tag is unknown, so the validator rejects it.
    rgb("prop.moon_rock.png", crate_on_grey());
    png("effect.frost.a.png", cloud(300, true, false));
    png("effect.frost.b.png", cloud(280, true, false));
    rgb("effect.fire.png", cloud(256, false, true));
    rgb("effect.fog.png", cloud(256, false, false));
    rgb("effect.smoke.png", cloud(256, false, false));
    png("effect.scorch_mark.png", cloud(128, true, false));
    png("effect.sparkle.png", cloud(64, true, false));
    rgb("veg.tree_oak.png", canopy_on_white());
    rgb("veg.bush.alt.png", canopy_on_white());
    rgb("prop.linen.png", sheet_on_white());
    rgb("prop.banner.png", sheet_on_white());
    rgb("prop.chest.png", stone_with_shadow((14, 14), 1.0));
    png("veg.fern.png", dirty_cutout(400, 400));
    png("prop.table.png", dirty_cutout(120, 300));
    png("prop.rug_small.png", dirty_cutout(300, 200));
    png("veg.fallen_log.png", block(300, 120, 240, 60));
    png("veg.sapling.png", block(400, 400, 60, 60));
    png("veg.reeds.png", block(400, 400, 398, 398));
    png("prop.cart.png", block(300, 120, 260, 60));
    png("wall.stone.cornr.png", wall_piece("es"));
    png("prop.Anvil.png", wall_piece("es"));
    for (name, bytes) in [
        ("prop.disc.jpg", &include_bytes!("disc.jpg")[..]),
        ("veg.stump.jpeg", include_bytes!("grey.jpg")),
        ("prop.cut.png", b"\x89PNG\r\n\x1a\n"),
        ("prop.junk.jpg", b"junk"),
        ("notes.txt", b"ignored"),
    ] {
        std::fs::write(raw.join(name), bytes).unwrap();
    }
    format!("{MANIFEST}{MORE}")
}
