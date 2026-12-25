//! `terrain/shore.bin` — shore classes and island census of a recipe-5
//! world at the 100 m cell grid (logic/02 §fine-formation shore classes).
//!
//! Layout, little-endian: magic `ARDASHOR`, major/minor `u16`, spacing µm
//! `u32`, width `u32`, height `u32`, run, island and landform counts
//! `u32`, then runs (`y u32, x u32, len u16, class u8`, row-major, no
//! overlap), then islands (`x_um i64, y_um i64, cells u32, top_m i16,
//! cause u8`), then landforms (`x_um i64, y_um i64, area_km2 u32,
//! relief_m i16, kind u8, cause u8`), then a BLAKE3 digest of everything
//! before it. Absent cells are
//! [`ShoreClass::None`]. The layer is optional: legacy and pre-shore
//! worlds simply have no file.

use super::{
    from_u8, put_i16, put_i64, put_u16, put_u32, take_enum, take_i16, take_i64, take_u16, take_u32,
};
use crate::error::FormatError;

/// Fixed relative path inside a world.
pub const SHORE_PATH: &str = "terrain/shore.bin";
const MAGIC: [u8; 8] = *b"ARDASHOR";
const MAJOR: u16 = 1;
const MINOR: u16 = 0;
const HEADER: usize = 8 + 2 + 2 + 4 * 6;
const RUN_BYTES: usize = 11;
const ISLAND_BYTES: usize = 23;
const LANDFORM_BYTES: usize = 24;

/// The kind of shore a 100 m cell belongs to (goals 15 and 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PartialOrd, Ord)]
#[repr(u8)]
pub enum ShoreClass {
    /// Not a shore cell.
    #[default]
    None = 0,
    /// Sandy beach: sediment-fed, low, usually in bays or at river mouths.
    SandBeach = 1,
    /// Shingle (gravel) beach: high-energy coast below eroding hard rock.
    ShingleBeach = 2,
    /// Cliff: high ground meeting the sea.
    Cliff = 3,
    /// Rocky shore: moderate relief without a beach.
    RockyShore = 4,
    /// Salt marsh: low, sheltered, muddy land margin.
    Marsh = 5,
    /// Tidal flat: very shallow, sheltered water margin.
    TidalFlat = 6,
    /// Estuary: enclosed water at a river mouth.
    Estuary = 7,
}

from_u8!(ShoreClass: None, SandBeach, ShingleBeach, Cliff, RockyShore, Marsh, TidalFlat, Estuary);

/// Why an island exists (goal 17).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum IslandCause {
    /// A drowned ridge or detached continental block.
    Continental = 0,
    /// A sand barrier island built by waves on a low coast.
    Barrier = 1,
    /// A volcanic arc edifice above a subduction margin.
    Volcanic = 2,
    /// Land between distributaries of a delta.
    Delta = 3,
}

from_u8!(IslandCause: Continental, Barrier, Volcanic, Delta);

/// A closed basin, a plateau or a glacial trough of the landform audit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum LandformKind {
    /// A large closed depression (endorheic sink, lake or inland sea).
    Basin = 0,
    /// A high surface of low relief.
    Plateau = 1,
    /// A glacially overdeepened trough (lake or fjord basin).
    GlacialTrough = 2,
}

from_u8!(LandformKind: Basin, Plateau, GlacialTrough);

/// The geological reason for a landform (goal 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum LandformCause {
    /// Crustal extension: a rift or graben.
    Rift = 0,
    /// Flexure beside a collision orogen: foreland or intermontane basin.
    Foreland = 1,
    /// A subduction margin: fore-arc, intra-arc or back-arc.
    Arc = 2,
    /// Crustal thickening in a collision orogen.
    Orogenic = 3,
    /// The uplifted flank of a rift.
    RiftShoulder = 4,
    /// Glacial overdeepening below an ice-age glacier.
    Glacial = 5,
    /// No cause found (reported, never silently kept for basins).
    Unexplained = 6,
}

from_u8!(LandformCause: Rift, Foreland, Arc, Orogenic, RiftShoulder, Glacial, Unexplained);

/// One audited landform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Landform {
    /// Centroid, micrometres from the terrain origin.
    pub x_um: i64,
    /// Centroid, micrometres from the terrain origin.
    pub y_um: i64,
    /// Area, km².
    pub area_km2: u32,
    /// Basin depth below spill or plateau mean height, metres.
    pub relief_m: i16,
    /// What it is.
    pub kind: LandformKind,
    /// Why it exists.
    pub cause: LandformCause,
}

/// One island of the census.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Island {
    /// Centroid, micrometres from the terrain origin.
    pub x_um: i64,
    /// Centroid, micrometres from the terrain origin.
    pub y_um: i64,
    /// Land cells (100 m).
    pub cells: u32,
    /// Highest point, metres.
    pub top_m: i16,
    /// Cause.
    pub cause: IslandCause,
}

/// Shore classes on a regular grid plus the island census.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShoreLayer {
    /// Grid spacing, micrometres (100 m for the area cell grid).
    pub spacing_um: u32,
    /// Cells per row.
    pub width: u32,
    /// Rows.
    pub height: u32,
    /// Row-major classes, `width * height` long.
    pub classes: Vec<ShoreClass>,
    /// Islands, in centroid row-major order.
    pub islands: Vec<Island>,
    /// Audited basins, plateaus and glacial troughs.
    pub landforms: Vec<Landform>,
}

impl ShoreLayer {
    /// Class at grid cell `(x, y)`; `None` outside the grid.
    #[must_use]
    pub fn class_at(&self, x: u32, y: u32) -> ShoreClass {
        if x >= self.width || y >= self.height {
            return ShoreClass::None;
        }
        let i = y as usize * self.width as usize + x as usize;
        self.classes.get(i).copied().unwrap_or_default()
    }

    /// Encodes the layer.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut runs: Vec<(u32, u32, u16, u8)> = Vec::new();
        let w = self.width as usize;
        for (y, row) in self.classes.chunks(w.max(1)).enumerate() {
            let mut x = 0;
            while x < row.len() {
                let c = row[x];
                let start = x;
                while x < row.len() && row[x] == c && x - start < usize::from(u16::MAX) {
                    x += 1;
                }
                if c != ShoreClass::None {
                    runs.push((
                        u32::try_from(y).unwrap_or(u32::MAX),
                        u32::try_from(start).unwrap_or(u32::MAX),
                        u16::try_from(x - start).unwrap_or(u16::MAX),
                        c as u8,
                    ));
                }
            }
        }
        let mut out = Vec::with_capacity(
            HEADER
                + runs.len() * RUN_BYTES
                + self.islands.len() * ISLAND_BYTES
                + self.landforms.len() * LANDFORM_BYTES
                + 32,
        );
        out.extend_from_slice(&MAGIC);
        put_u16(&mut out, MAJOR);
        put_u16(&mut out, MINOR);
        for v in [
            self.spacing_um,
            self.width,
            self.height,
            u32::try_from(runs.len()).unwrap_or(u32::MAX),
            u32::try_from(self.islands.len()).unwrap_or(u32::MAX),
            u32::try_from(self.landforms.len()).unwrap_or(u32::MAX),
        ] {
            put_u32(&mut out, v);
        }
        for (y, x, len, c) in runs {
            put_u32(&mut out, y);
            put_u32(&mut out, x);
            put_u16(&mut out, len);
            out.push(c);
        }
        for island in &self.islands {
            put_i64(&mut out, island.x_um);
            put_i64(&mut out, island.y_um);
            put_u32(&mut out, island.cells);
            put_i16(&mut out, island.top_m);
            out.push(island.cause as u8);
        }
        for f in &self.landforms {
            put_i64(&mut out, f.x_um);
            put_i64(&mut out, f.y_um);
            put_u32(&mut out, f.area_km2);
            put_i16(&mut out, f.relief_m);
            out.push(f.kind as u8);
            out.push(f.cause as u8);
        }
        let digest = blake3::hash(&out);
        out.extend_from_slice(digest.as_bytes());
        out
    }

    /// Decodes and verifies a layer read from `path`.
    ///
    /// # Errors
    /// Bad magic or version, truncation, checksum mismatch, unknown
    /// discriminants, overlapping or out-of-grid runs.
    pub fn decode(bytes: &[u8], path: &str) -> Result<Self, FormatError> {
        let eof = |expected: usize| FormatError::eof(path, bytes.len(), expected);
        if bytes.len() < HEADER + 32 {
            return Err(eof(HEADER + 32));
        }
        if bytes[..8] != MAGIC {
            return Err(FormatError::bad_magic(path, "shore"));
        }
        let at = &mut 8;
        let major = take_u16(bytes, at);
        if major != MAJOR {
            return Err(FormatError::unknown(path, "shore major version", major));
        }
        let _minor = take_u16(bytes, at);
        let (spacing_um, width, height) = (
            take_u32(bytes, at),
            take_u32(bytes, at),
            take_u32(bytes, at),
        );
        let (run_count, island_count, form_count) = (
            take_u32(bytes, at) as usize,
            take_u32(bytes, at) as usize,
            take_u32(bytes, at) as usize,
        );
        let body = HEADER
            + run_count * RUN_BYTES
            + island_count * ISLAND_BYTES
            + form_count * LANDFORM_BYTES;
        if bytes.len() != body + 32 {
            return Err(eof(body + 32));
        }
        let bad = |reason| FormatError::Shore {
            path: path.to_owned(),
            reason,
        };
        if blake3::hash(&bytes[..body]).as_bytes() != &bytes[body..] {
            return Err(bad("checksum mismatch"));
        }
        let cells = (width as usize)
            .checked_mul(height as usize)
            .filter(|&c| c <= 1 << 32)
            .ok_or_else(|| FormatError::DimensionsOverflow {
                path: path.to_owned(),
                width,
                height,
            })?;
        let mut classes = vec![ShoreClass::None; cells];
        for _ in 0..run_count {
            let (y, x) = (take_u32(bytes, at), take_u32(bytes, at));
            let len = u32::from(take_u16(bytes, at));
            let c = take_enum(path, "shore class", ShoreClass::from_u8, bytes, at)?;
            if y >= height || x.checked_add(len).is_none_or(|end| end > width) {
                return Err(bad("run outside the grid"));
            }
            let start = y as usize * width as usize + x as usize;
            for v in &mut classes[start..start + len as usize] {
                if *v != ShoreClass::None {
                    return Err(bad("overlapping runs"));
                }
                *v = c;
            }
        }
        // Fields are read in the order of the stored rows.
        let mut islands = Vec::with_capacity(island_count);
        for _ in 0..island_count {
            islands.push(Island {
                x_um: take_i64(bytes, at),
                y_um: take_i64(bytes, at),
                cells: take_u32(bytes, at),
                top_m: take_i16(bytes, at),
                cause: take_enum(path, "island cause", IslandCause::from_u8, bytes, at)?,
            });
        }
        let mut landforms = Vec::with_capacity(form_count);
        for _ in 0..form_count {
            landforms.push(Landform {
                x_um: take_i64(bytes, at),
                y_um: take_i64(bytes, at),
                area_km2: take_u32(bytes, at),
                relief_m: take_i16(bytes, at),
                kind: take_enum(path, "landform kind", LandformKind::from_u8, bytes, at)?,
                cause: take_enum(path, "landform cause", LandformCause::from_u8, bytes, at)?,
            });
        }
        Ok(Self {
            spacing_um,
            width,
            height,
            classes,
            islands,
            landforms,
        })
    }
}
