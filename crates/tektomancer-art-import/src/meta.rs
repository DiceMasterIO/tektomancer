//! Catalogue metadata for imported assets: inherited from the base
//! (placeholder) library's record of the same id, else sensible defaults
//! per class and name, then overridden by the manifest.

use crate::image_io::GenMeta;
use crate::manifest::{AssetEntry, LibrarySection};
use crate::naming::{is_water, Target};
use tektomancer_tactical::catalog::{
    Asset, AssetClass, Catalog, Cover, Footprint, Layer, WallPiece, EFFECT_DECAL_TAG,
    EFFECT_TEXTURE_TAG,
};
use tektomancer_tactical::compose::{FIXED_POSE, ROT_FREE};
use tektomancer_tactical::placeholders::ground;

/// The base libraries' records, top first.
#[derive(Debug, Clone, Default)]
pub struct Base {
    assets: Vec<Asset>,
}

impl Base {
    /// Collects the records of base catalogues, top first.
    #[must_use]
    pub fn new(catalogs: &[Catalog]) -> Self {
        Self {
            assets: catalogs.iter().flat_map(|c| c.assets.clone()).collect(),
        }
    }

    /// The base record standing for `target`: same id, same ground key or
    /// same kit and role.
    #[must_use]
    pub fn find(&self, target: &Target) -> Option<&Asset> {
        match target {
            Target::Texture { key } => self
                .assets
                .iter()
                .find(|a| a.class.is_texture() && a.ground.as_deref() == Some(key)),
            Target::Wall { kit, role } => self.assets.iter().find(|a| {
                a.wall
                    .as_ref()
                    .is_some_and(|w| &w.kit == kit && w.role == *role)
            }),
            Target::Effect { .. } => {
                let id = target.base_id();
                self.assets.iter().find(|a| {
                    a.class.is_effect() && tektomancer_tactical::library::effect_base(&a.id) == id
                })
            }
            _ => {
                let id = target.base_id();
                self.assets.iter().find(|a| a.id == id)
            }
        }
    }

    /// Whether any base library covers this slot.
    #[must_use]
    pub fn covers(&self, slot: &str) -> bool {
        if let Some(key) = slot.strip_prefix("ground:") {
            return self.assets.iter().any(|a| a.ground.as_deref() == Some(key));
        }
        if let Some(kit) = slot.strip_prefix("wall:") {
            return self
                .assets
                .iter()
                .any(|a| a.wall.as_ref().is_some_and(|w| w.kit == kit));
        }
        if slot.starts_with("effect.") {
            return self.assets.iter().any(|a| {
                a.class.is_effect() && tektomancer_tactical::library::effect_base(&a.id) == slot
            });
        }
        self.assets.iter().any(|a| a.id == slot)
    }
}

/// A record with no base to inherit from.
#[must_use]
pub fn class_default(target: &Target) -> Asset {
    let mut a = Asset::blank(String::new(), AssetClass::Prop, Layer::Prop);
    match target {
        Target::Texture { key } => {
            let water = is_water(key);
            a.class = if water {
                AssetClass::Water
            } else {
                AssetClass::Ground
            };
            a.layer = if water { Layer::Water } else { Layer::Ground };
            a.rotations = vec![0, 90, 180, 270];
            a.mirror = true;
            a.tileable = true;
            a.ground = Some(key.clone());
            let side = ground::squares(key);
            a.footprint = Footprint { w: side, h: side };
            if ground::STRUCTURED.contains(&key.as_str()) {
                a.tags.free.push("structured".into());
            }
        }
        Target::Wall { kit, role } => {
            a.class = AssetClass::Wall;
            a.layer = Layer::Wall;
            a.rotations = vec![0, 90, 180, 270];
            a.blocks_sight = kit != "drystone";
            a.blocks_movement = true;
            a.cover = if kit == "drystone" {
                Cover::ThreeQuarters
            } else {
                Cover::Full
            };
            a.casts_shadow = true;
            a.height_ft = match kit.as_str() {
                "drystone" => 4,
                "hedge" | "wattle" => 6,
                "city_wall" => 20,
                _ => 10,
            };
            a.wall = Some(WallPiece {
                kit: kit.clone(),
                role: *role,
            });
        }
        Target::Prop { name } => prop_default(&mut a, name),
        Target::Vegetation { name } => veg_default(&mut a, name),
        Target::Effect { name } => effect_default(&mut a, name),
    }
    a
}

/// Effects never block, cover, light or cast shadows (a consumer draws them
/// over tiles); a texture tiles, a decal is one patch.
fn effect_default(a: &mut Asset, name: &str) {
    let decal = crate::vocab::EFFECT_DECALS.contains(&name);
    a.class = AssetClass::Effect;
    a.layer = Layer::Floor;
    a.footprint = Footprint { w: 2, h: 2 };
    a.rotations = vec![0, 90, 180, 270];
    a.mirror = true;
    a.tileable = !decal;
    a.tags.biome.clear();
    a.tags.culture.clear();
    a.tags.free.push(
        if decal {
            EFFECT_DECAL_TAG
        } else {
            EFFECT_TEXTURE_TAG
        }
        .into(),
    );
}

fn prop_default(a: &mut Asset, name: &str) {
    a.class = AssetClass::Prop;
    a.rotations = vec![0, 90, 180, 270];
    a.mirror = true;
    let flat = ["rug", "deck", "planks", "bridge", "grave", "drain"];
    if flat.iter().any(|f| name.contains(f)) {
        a.layer = Layer::Floor;
        return;
    }
    a.blocks_movement = true;
    a.cover = Cover::Half;
    a.casts_shadow = true;
    a.height_ft = 3;
    if name.contains("boat") {
        a.placement.on_water = true;
        a.blocks_movement = false;
        a.cover = Cover::None;
        a.footprint = Footprint { w: 1, h: 2 };
    }
}

fn veg_default(a: &mut Asset, name: &str) {
    a.class = AssetClass::Vegetation;
    a.rotations = vec![0, 90, 180, 270];
    a.mirror = true;
    a.tags.free.push("plant".into());
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    if name.starts_with("tree_") {
        a.layer = Layer::Canopy;
        a.footprint = Footprint { w: 3, h: 3 };
        a.cover = Cover::Half;
        a.casts_shadow = true;
        a.height_ft = 30;
        a.placement.clearance_squares = 1;
        a.tags.free = vec!["tree".into()];
    } else if has(&["stones", "pebble", "scree", "rock_small", "lichen_rock"]) {
        // Small scattered rocks are stepped over: difficult terrain, never
        // an obstacle (the rules contract, logic/12 §scene-sidecar); a lone
        // small rock still gives half cover.
        a.difficult_terrain = true;
        a.cover = if has(&["rock_small", "lichen_rock"]) {
            Cover::Half
        } else {
            Cover::None
        };
        a.casts_shadow = true;
        a.height_ft = 2;
        a.tags.free = vec!["rock".into()];
    } else if has(&["rock", "boulder", "stone"]) {
        a.blocks_movement = true;
        a.cover = Cover::Half;
        a.casts_shadow = true;
        a.height_ft = 3;
        a.tags.free = vec!["rock".into()];
    } else if has(&["lily"]) {
        a.placement.on_water = true;
    } else if has(&[
        "bush", "juniper", "heather", "reed", "cattail", "fern", "grass",
    ]) {
        a.difficult_terrain = true;
        a.cover = if has(&["bush", "juniper"]) {
            Cover::Half
        } else {
            Cover::None
        };
        a.casts_shadow = true;
        a.height_ft = if has(&["bush", "juniper", "reed"]) {
            4
        } else {
            2
        };
    }
}

/// Provenance and licence inputs for one file.
#[derive(Debug, Clone, Copy)]
pub struct Origin<'a> {
    /// The raw file name.
    pub file: &'a str,
    /// The manifest's `[library]` section.
    pub library: &'a LibrarySection,
    /// The matching manifest entry.
    pub entry: Option<&'a AssetEntry>,
    /// Metadata found in the PNG.
    pub found: &'a GenMeta,
}

/// The provenance string, and whether the generator is still unknown.
#[must_use]
pub fn provenance(o: Origin<'_>) -> (String, bool) {
    let e = o.entry;
    let pick = |f: fn(&AssetEntry) -> Option<String>| e.and_then(f);
    let tool = pick(|e| e.tool.clone()).or_else(|| o.library.tool.clone());
    let model = pick(|e| e.model.clone())
        .or_else(|| o.library.model.clone())
        .or_else(|| o.found.model.clone());
    let prompt = pick(|e| e.prompt.clone()).or_else(|| o.found.prompt.clone());
    let seed = e.and_then(|e| e.seed).or(o.found.seed);
    let mut parts = Vec::new();
    match (&tool, &model) {
        (Some(t), Some(m)) => parts.push(format!("{t} / {m}")),
        (Some(t), None) => parts.push(t.clone()),
        (None, Some(m)) => parts.push(m.clone()),
        (None, None) => parts.push("AI-generated (tool unknown)".into()),
    }
    if let Some(p) = prompt {
        parts.push(format!("prompt: \"{p}\""));
    }
    if let Some(s) = seed {
        parts.push(format!("seed {s}"));
    }
    if let Some(a) = &o.library.author {
        parts.push(format!("curated by {a}"));
    }
    parts.push(format!("raw file {}; tektomancer tactical import", o.file));
    (parts.join("; "), tool.is_none() && model.is_none())
}

/// Applies manifest overrides to a record.
pub fn apply_entry(a: &mut Asset, e: &AssetEntry) {
    if let Some([w, h]) = e.footprint {
        a.footprint = Footprint { w, h };
    }
    if let Some(v) = e.height_ft {
        a.height_ft = v;
    }
    if let Some(v) = e.cover {
        a.cover = v;
    }
    if let Some(v) = e.layer {
        a.layer = v;
    }
    if let Some(v) = e.blocks_sight {
        a.blocks_sight = v;
    }
    if let Some(v) = e.blocks_movement {
        a.blocks_movement = v;
    }
    if let Some(v) = e.difficult_terrain {
        a.difficult_terrain = v;
    }
    if let Some(t) = &e.tags {
        a.tags = t.clone();
    }
    for (flag, tag) in [
        (e.structured, "structured"),
        (e.rot_free, ROT_FREE),
        (e.fixed_pose, FIXED_POSE),
    ] {
        if let Some(on) = flag {
            a.tags.free.retain(|t| t != tag);
            if on {
                a.tags.free.push(tag.into());
            }
        }
    }
}

/// Whether a record is a structured texture.
#[must_use]
pub fn is_structured(a: &Asset) -> bool {
    a.tags.free.iter().any(|t| t == "structured")
}
