//! Hand-made maps that reach what the built-in layouts do not.

use crate::{lib, library, parts, place, put, wall};
use std::sync::OnceLock;
use tektomancer_tactical::catalog::{AssetClass, WallRole};
use tektomancer_tactical::compose::world_tint::{WorldTint, DEFAULT_STRENGTH_Q12};
use tektomancer_tactical::layout::{AssetRef, EdgeAxis, LightSource, TacticalLayout};
use tektomancer_tactical::{Library, Rgba};

use EdgeAxis::{Horizontal as H, Vertical as V};

/// Every ground texture key of the placeholder library.
fn grounds() -> Vec<String> {
    let mut keys: Vec<_> = (lib().catalog.assets.iter())
        .filter_map(|a| a.ground.clone())
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

fn light(l: &mut TacticalLayout, x: f32, y: f32, radius_ft: u16) {
    let colour = [255, 190, 110];
    l.lights.push(LightSource {
        x,
        y,
        radius_ft,
        colour,
    });
}

/// Patches of every ground, dry to lush, with cliffs, snow and water.
pub fn highlands() -> TacticalLayout {
    let keys = grounds();
    let mut l = TacticalLayout::new("highlands", 28, 20, "grass");
    l.origin = Some([-40, 512]);
    for y in 0..20u32 {
        for x in 0..28u32 {
            let sq = l.square_mut(x, y).unwrap();
            sq.ground = keys[((x / 3 + (y / 3) * 10) as usize) % keys.len()].clone();
            sq.dryness = (x * 9) as u8;
            sq.elevation_ft = match (x, y) {
                (18.., ..6) => 3_200,
                (18.., 6..9) => 3_180,
                _ => 3_000 + 5 * ((x / 4 + y / 3) % 3) as i16,
            };
            if y >= 16 {
                sq.ground = if x % 9 < 4 { "snow" } else { "rock" }.into();
                sq.elevation_ft += 40 * (x / 7) as i16;
            }
            if (11..14).contains(&y) && x > 3 {
                sq.water_depth_ft = [2, 4, 5, 9][(x / 6) as usize % 4];
                sq.ground = "mud".into();
            }
        }
    }
    for (i, id) in ["prop.crate", "veg.tree_oak", "veg.rock_large", "veg.bush"]
        .iter()
        .enumerate()
    {
        put(&mut l, id, 3.0 + 6.0 * i as f32, 9.5);
        put(&mut l, id, 21.0 + i as f32 * 1.5, 5.0);
    }
    l
}

/// A lit house: every edge piece, partitions, a party wall, a secret door,
/// walls of two kits meeting and floor props.
pub fn house() -> TacticalLayout {
    let mut l = TacticalLayout::new("house", 14, 10, "grass");
    for y in 1..9 {
        for x in 1..13 {
            l.square_mut(x, y).unwrap().ground = "planks".into();
        }
    }
    for x in 1..13 {
        l.walls.push(wall(x, 1, H, WallRole::Run, "stone"));
        l.walls.push(wall(x, 9, H, WallRole::Run, "timber"));
    }
    for y in 1..9 {
        l.walls.push(wall(1, y, V, WallRole::Run, "stone"));
        l.walls.push(wall(13, y, V, WallRole::Run, "stone"));
        let mut inner = wall(5, y, V, WallRole::Run, "timber");
        inner.tags.push("partition".into());
        l.walls.push(inner);
        l.walls.push(wall(9, y, V, WallRole::Run, "timber"));
    }
    // Later segments on an edge win.
    l.walls.push(wall(3, 1, H, WallRole::Window, "stone"));
    l.walls.push(wall(7, 1, H, WallRole::Door, "stone"));
    l.walls.push(wall(11, 9, H, WallRole::Gate, "timber"));
    l.walls.push(wall(9, 4, V, WallRole::Window, "timber"));
    for (x, y, tag) in [(5, 3, "partition"), (9, 6, "secret"), (9, 2, "party")] {
        let mut door = wall(x, y, V, WallRole::Door, "timber");
        door.tags.push(tag.into());
        l.walls.push(door);
    }
    put(&mut l, "prop.barrel", 2.5, 2.5);
    put(&mut l, "prop.table", 7.0, 5.0);
    put(&mut l, "prop.hearth", 11.5, 2.0);
    for x in 0..6 {
        let class = Some(AssetClass::Prop);
        let tags = vec!["function:inn".into()];
        let query = AssetRef::Query { class, tags };
        place(&mut l, query, 1.5 + 2.0 * x as f32, 7.5);
    }
    // In a room, on a wall line, in a doorway and off the map.
    for (x, y, ft) in [(3.0, 4.0, 30), (9.0, 7.5, 25), (7.5, 1.0, 20)] {
        light(&mut l, x, y, ft);
    }
    light(&mut l, -1.0, 5.0, 40);
    l
}

/// A cave: a closed natural outline, an open one and a kit wall beside it.
pub fn cave() -> TacticalLayout {
    let mut l = TacticalLayout::new("cave", 12, 10, "cave_floor");
    let inside = |x: i64, y: i64| (1..7).contains(&x) && (1..9).contains(&y) && x <= y;
    for y in 0..10_i64 {
        for x in 0..12_i64 {
            let (ux, uy) = (x as u32, y as u32);
            if inside(x, y) != inside(x, y - 1) {
                l.walls.push(wall(ux, uy, H, WallRole::Run, "cave"));
            }
            if inside(x, y) != inside(x - 1, y) {
                l.walls.push(wall(ux, uy, V, WallRole::Run, "cave"));
            }
        }
    }
    for y in 0..4 {
        l.walls.push(wall(8, y, V, WallRole::Run, "cave"));
    }
    for x in 8..12 {
        l.walls.push(wall(x, 4, H, WallRole::Run, "cave"));
    }
    for w in &mut l.walls {
        w.tags.push("natural".into());
    }
    for y in 6..9 {
        l.walls.push(wall(9, y, V, WallRole::Run, "stone"));
    }
    light(&mut l, 2.5, 6.5, 30);
    light(&mut l, 10.5, 2.5, 20);
    l
}

/// The placeholder with four takes of the barrel, bush, stone run, dock
/// planks and a plank floor far from its other finish, free to turn, and
/// with no fixed poses.
pub fn varied() -> &'static Library {
    static LIB: OnceLock<Library> = OnceLock::new();
    LIB.get_or_init(|| {
        let (mut catalog, mut images) = parts();
        for a in &mut catalog.assets {
            a.tags.free.retain(|t| t != "fixed_pose");
        }
        for id in [
            "prop.barrel",
            "veg.bush",
            "wall.stone.run",
            "prop.dock_planks",
        ] {
            let a = catalog.assets.iter_mut().find(|a| a.id == id).unwrap();
            a.tags.free.push("rot_free".into());
            let a = a.clone();
            for take in 1..4 {
                let mut alt = a.clone();
                alt.id = format!("{id}.alt{take}");
                let mut img: Rgba = images[id].clone();
                for px in img.data.as_chunks_mut::<4>().0 {
                    px[take % 3] = px[take % 3].saturating_add(60);
                }
                images.insert(alt.id.clone(), img);
                catalog.assets.push(alt);
            }
        }
        // Two finishes of one floor: a walled room draws one of them.
        let dark = images.get_mut("ground.planks.1").unwrap();
        for px in dark.data.as_chunks_mut::<4>().0 {
            *px = [px[0] / 3, px[1] / 3, px[2] / 3, px[3]];
        }
        library((catalog, images))
    })
}

/// Rows of barrels, bushes and trees under a stone wall, for [`varied`].
pub fn thicket() -> TacticalLayout {
    let mut l = TacticalLayout::new("thicket", 36, 8, "grass");
    let ids = ["prop.barrel", "veg.bush", "veg.tree_birch", "prop.cart"];
    for y in 0..8u32 {
        for x in 0..36u32 {
            let id = ids[((x + 3 * y) % 4) as usize];
            if y % 2 == 0 {
                put(&mut l, id, x as f32 + 0.5, y as f32 + 0.5);
            }
        }
        if y == 4 {
            for x in 0..36 {
                l.walls.push(wall(x, y, H, WallRole::Run, "stone"));
            }
        }
    }
    // An explicit turn, a mirror and a pinned take keep their pose.
    l.placements[1].rotation = 90;
    l.placements[5].mirror = true;
    l.placements[9].rotation = 180;
    put(&mut l, "prop.barrel.alt2", 3.5, 7.5);
    // Touching floor pieces are one structure and share a take.
    for x in [2.5, 3.5, 4.5, 9.5, 20.5] {
        put(&mut l, "prop.dock_planks", x, 1.5);
    }
    put(&mut l, "prop.dock_planks", 3.5, 2.5);
    let vegetation = AssetRef::Query {
        class: Some(AssetClass::Vegetation),
        tags: Vec::new(),
    };
    for x in 0..18 {
        place(&mut l, vegetation.clone(), 2.0 * x as f32 + 0.5, 5.5);
    }
    l
}

/// A colour lattice every four squares around `l`, which has an origin.
pub fn tint(l: &TacticalLayout) -> WorldTint {
    let [x, y] = l.origin.unwrap();
    let size = (l.width as usize / 4 + 4, l.height as usize / 4 + 4);
    let points = size.0 * size.1;
    let ground = (0..points)
        .map(|i| [(40 + i * 3 % 200) as u8, 120, (220 - i * 5 % 200) as u8])
        .collect();
    WorldTint {
        origin: [x.div_euclid(4) * 4 - 4, y.div_euclid(4) * 4 - 4],
        step: 4,
        size,
        ground,
        water: vec![[30, 90, 140]; points],
        strength_q12: DEFAULT_STRENGTH_Q12,
    }
}
