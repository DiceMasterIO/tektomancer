//! The tactical asset catalogue format (goal 58).
//!
//! A library is a directory holding `catalog.json` plus the image files it
//! names. The JSON is the contract with the art library, so every field here
//! is documented in `crates/tektomancer-tactical/README.md`; change both together.

use serde::{Deserialize, Serialize};

/// The catalogue schema version this crate reads and writes.
pub const FORMAT_VERSION: u32 = 1;

/// A whole asset library: metadata plus every asset record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    /// Schema version; must equal [`FORMAT_VERSION`].
    pub format_version: u32,
    /// Short library name, e.g. `placeholder`.
    pub library: String,
    /// Version of the art itself; part of the render's identity.
    pub library_version: String,
    /// Source art resolution: pixels per 5-ft square.
    pub pixels_per_square: u32,
    /// Allowed values for the controlled tag lists.
    #[serde(default)]
    pub vocabulary: TagVocabulary,
    /// Every asset in the library.
    pub assets: Vec<Asset>,
}

/// The controlled vocabularies that asset tags are checked against.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TagVocabulary {
    /// Biomes, e.g. `temperate`.
    #[serde(default)]
    pub biome: Vec<String>,
    /// Cultures, e.g. `human`.
    #[serde(default)]
    pub culture: Vec<String>,
    /// Wealth levels, e.g. `poor`.
    #[serde(default)]
    pub wealth: Vec<String>,
    /// Building functions, e.g. `warehouse`.
    #[serde(default)]
    pub function: Vec<String>,
}

impl TagVocabulary {
    /// Appends every tag of `from` not already listed.
    pub fn merge(&mut self, from: &Self) {
        for (dst, src) in [
            (&mut self.biome, &from.biome),
            (&mut self.culture, &from.culture),
            (&mut self.wealth, &from.wealth),
            (&mut self.function, &from.function),
        ] {
            for t in src {
                if !dst.contains(t) {
                    dst.push(t.clone());
                }
            }
        }
    }
}

/// One asset record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    /// Unique, stable identifier, e.g. `prop.barrel`.
    pub id: String,
    /// Asset class.
    pub class: AssetClass,
    /// Image path relative to the library directory (PNG, RGBA).
    pub image: String,
    /// Size in 5-ft squares, before rotation.
    pub footprint: Footprint,
    /// Pivot in squares from the image's top-left corner; defaults to the centre.
    #[serde(default)]
    pub anchor: Option<Anchor>,
    /// Allowed clockwise rotations in degrees: any of 0, 90, 180, 270.
    #[serde(default = "default_rotations")]
    pub rotations: Vec<u16>,
    /// Whether a horizontal mirror may be applied.
    #[serde(default)]
    pub mirror: bool,
    /// Classification tags.
    #[serde(default)]
    pub tags: Tags,
    /// Where the asset may be placed.
    #[serde(default)]
    pub placement: PlacementRules,
    /// Blocks line of sight.
    #[serde(default)]
    pub blocks_sight: bool,
    /// Blocks movement through the squares it covers.
    #[serde(default)]
    pub blocks_movement: bool,
    /// Its squares are difficult terrain.
    #[serde(default)]
    pub difficult_terrain: bool,
    /// Cover granted to a creature behind it.
    #[serde(default)]
    pub cover: Cover,
    /// Light emitted, if any.
    #[serde(default)]
    pub light: Option<Light>,
    /// Render layer.
    pub layer: Layer,
    /// Order within the layer; higher draws later.
    #[serde(default)]
    pub z: i16,
    /// Whether the lighting pass casts a drop shadow for it.
    #[serde(default)]
    pub casts_shadow: bool,
    /// Height hint in feet; sets drop-shadow length.
    #[serde(default)]
    pub height_ft: u16,
    /// Texture tiles seamlessly (ground and water); checked by the seam rule.
    #[serde(default)]
    pub tileable: bool,
    /// Ground or water type key this texture paints, e.g. `grass`.
    #[serde(default)]
    pub ground: Option<String>,
    /// Wall-kit membership, for `wall` assets.
    #[serde(default)]
    pub wall: Option<WallPiece>,
    /// Where the art came from (tool, prompt, author).
    pub provenance: String,
    /// Licence under which the art may be used.
    pub licence: String,
}

fn default_rotations() -> Vec<u16> {
    vec![0]
}

impl Asset {
    /// A temperate, human 1 × 1 record with nothing else set, for a
    /// generator or importer to fill in.
    #[must_use]
    pub fn blank(id: String, class: AssetClass, layer: Layer) -> Self {
        Self {
            id,
            class,
            image: String::new(),
            footprint: Footprint { w: 1, h: 1 },
            anchor: None,
            rotations: default_rotations(),
            mirror: false,
            tags: Tags {
                biome: vec!["temperate".into()],
                culture: vec!["human".into()],
                ..Tags::default()
            },
            placement: PlacementRules::default(),
            blocks_sight: false,
            blocks_movement: false,
            difficult_terrain: false,
            cover: Cover::None,
            light: None,
            layer,
            z: 0,
            casts_shadow: false,
            height_ft: 0,
            tileable: false,
            ground: None,
            wall: None,
            provenance: String::new(),
            licence: String::new(),
        }
    }

    /// The anchor and footprint size `(ax, ay, w, h)`, in squares, after
    /// mirroring and then `turns` clockwise quarter turns.
    #[must_use]
    pub fn posed_anchor(&self, turns: u8, mirror: bool) -> (f32, f32, f32, f32) {
        let anchor = self.anchor_or_centre();
        let (mut ax, mut ay) = (anchor.x, anchor.y);
        let (mut w, mut h) = (self.footprint.w as f32, self.footprint.h as f32);
        if mirror {
            ax = w - ax;
        }
        for _ in 0..turns % 4 {
            // A clockwise turn maps (x, y) in a w × h image to (h - y, x).
            (ax, ay) = (h - ay, ax);
            (w, h) = (h, w);
        }
        (ax, ay, w, h)
    }

    /// The anchor, defaulting to the footprint centre.
    #[must_use]
    pub fn anchor_or_centre(&self) -> Anchor {
        self.anchor.unwrap_or(self.footprint_centre())
    }

    /// The centre of the footprint, in squares.
    #[must_use]
    pub fn footprint_centre(&self) -> Anchor {
        Anchor {
            x: self.footprint.w as f32 / 2.0,
            y: self.footprint.h as f32 / 2.0,
        }
    }
}

/// The asset classes of goal 59.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetClass {
    /// Tileable ground texture.
    Ground,
    /// Wall-kit piece, drawn on square edges and vertices.
    Wall,
    /// Furniture, goods, vehicles and structures.
    Prop,
    /// Trees, bushes, reeds and rocks.
    Vegetation,
    /// Tileable water texture.
    Water,
    /// Transparent effect art (frost, fire, scorch marks, fog) that a
    /// consumer draws over tiles. Layouts never place it and the compositor
    /// never draws it; it is listed and served through the tactical API.
    /// Tagged `effect:texture` (tileable) or `effect:decal` (single patch).
    Effect,
    /// Any class this version does not know; rejected by the validator.
    #[serde(other)]
    Unknown,
}

impl AssetClass {
    /// Ground and water are opaque tileable textures; the rest are cut-outs.
    #[must_use]
    pub fn is_texture(self) -> bool {
        matches!(self, Self::Ground | Self::Water)
    }

    /// Effect art: transparent, drawn by the consumer, never by the compositor.
    #[must_use]
    pub fn is_effect(self) -> bool {
        self == Self::Effect
    }
}

/// Free tag of a tileable effect texture.
pub const EFFECT_TEXTURE_TAG: &str = "effect:texture";
/// Free tag of a single-patch effect decal.
pub const EFFECT_DECAL_TAG: &str = "effect:decal";

/// Footprint in squares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Footprint {
    /// Width in squares.
    pub w: u32,
    /// Height in squares.
    pub h: u32,
}

/// A pivot point, in squares from the image's top-left corner.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    /// Squares right of the image's left edge.
    pub x: f32,
    /// Squares below the image's top edge.
    pub y: f32,
}

/// Classification tags. The first four lists are controlled by the
/// catalogue's [`TagVocabulary`]; `free` is unchecked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tags {
    /// Biomes the asset suits.
    #[serde(default)]
    pub biome: Vec<String>,
    /// Cultures the asset suits.
    #[serde(default)]
    pub culture: Vec<String>,
    /// Wealth levels the asset suits.
    #[serde(default)]
    pub wealth: Vec<String>,
    /// Building functions the asset suits.
    #[serde(default)]
    pub function: Vec<String>,
    /// Free-form tags, e.g. `container`.
    #[serde(default)]
    pub free: Vec<String>,
}

/// Placement rules for dressing (goal 64 consumes these).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacementRules {
    /// Must stand on water (boats).
    #[serde(default)]
    pub on_water: bool,
    /// Must touch a wall edge.
    #[serde(default)]
    pub against_wall: bool,
    /// Prefers squares next to a road.
    #[serde(default)]
    pub near_road: bool,
    /// Empty squares required around the footprint.
    #[serde(default)]
    pub clearance_squares: u8,
    /// Ground types it may stand on; empty means any.
    #[serde(default)]
    pub ground: Vec<String>,
}

/// SRD cover levels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cover {
    /// No cover.
    #[default]
    None,
    /// Half cover (+2 AC).
    Half,
    /// Three-quarters cover (+5 AC).
    ThreeQuarters,
    /// Total cover. Serialised as `total` (the SRD term); `full` is
    /// accepted on input as an alias.
    #[serde(rename = "total", alias = "full")]
    Full,
}

impl From<Cover> for tektomancer_ids::Cover {
    fn from(c: Cover) -> Self {
        match c {
            Cover::None => Self::None,
            Cover::Half => Self::Half,
            Cover::ThreeQuarters => Self::ThreeQuarters,
            Cover::Full => Self::Total,
        }
    }
}

impl From<tektomancer_ids::Cover> for Cover {
    fn from(c: tektomancer_ids::Cover) -> Self {
        match c {
            tektomancer_ids::Cover::None => Self::None,
            tektomancer_ids::Cover::Half => Self::Half,
            tektomancer_ids::Cover::ThreeQuarters => Self::ThreeQuarters,
            tektomancer_ids::Cover::Total => Self::Full,
        }
    }
}

/// A light source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Light {
    /// Bright-light radius in feet.
    pub radius_ft: u16,
    /// RGB colour.
    pub colour: [u8; 3],
}

/// Render layers, drawn in declaration order (goal 62).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    /// Ground textures.
    Ground,
    /// Water textures.
    Water,
    /// Floors over ground or water: docks, bridges, rugs.
    Floor,
    /// Props and low vegetation.
    Prop,
    /// Wall kits.
    Wall,
    /// Tree canopies and roofs, drawn last.
    Canopy,
}

/// Membership of a wall kit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallPiece {
    /// Kit name, e.g. `stone`.
    pub kit: String,
    /// The piece's role in the kit.
    pub role: WallRole,
}

/// Wall-kit piece roles. Edge pieces span one square edge, drawn horizontally
/// (west to east) through the image centre. Joint pieces sit on a grid vertex
/// at the image centre; their canonical arms are listed per role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WallRole {
    /// Plain wall along one edge.
    Run,
    /// Doorway along one edge.
    Door,
    /// Wall with a window along one edge.
    Window,
    /// Wide gate along one edge.
    Gate,
    /// Joint with arms east and south.
    Corner,
    /// Joint with arms east, south and west.
    Tee,
    /// Joint with arms in all four directions.
    Cross,
    /// Joint with one arm, east.
    End,
    /// Optional joint on a straight run, arms east and west.
    Post,
}

impl WallRole {
    /// Every role, edge pieces first.
    pub const ALL: [Self; 9] = [
        Self::Run,
        Self::Door,
        Self::Window,
        Self::Gate,
        Self::Corner,
        Self::Tee,
        Self::Cross,
        Self::End,
        Self::Post,
    ];

    /// The role's serialised (snake case) name, as used in asset ids.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::Door => "door",
            Self::Window => "window",
            Self::Gate => "gate",
            Self::Corner => "corner",
            Self::Tee => "tee",
            Self::Cross => "cross",
            Self::End => "end",
            Self::Post => "post",
        }
    }

    /// Edge pieces span an edge; the rest are vertex joints.
    #[must_use]
    pub fn is_edge(self) -> bool {
        matches!(self, Self::Run | Self::Door | Self::Window | Self::Gate)
    }

    /// Roles every kit must provide.
    pub const REQUIRED: [Self; 5] = [Self::Run, Self::Corner, Self::Tee, Self::Cross, Self::End];
}

/// Parses a catalogue from JSON text.
///
/// # Errors
/// Returns the serde error for malformed JSON or schema violations.
pub fn parse(json: &str) -> Result<Catalog, serde_json::Error> {
    serde_json::from_str(json)
}

/// Serialises a catalogue as pretty JSON.
///
/// # Errors
/// Returns the serde error if serialisation fails.
pub fn to_json(catalog: &Catalog) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(catalog)
}
