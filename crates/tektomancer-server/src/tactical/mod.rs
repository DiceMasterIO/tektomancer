//! Tactical battle maps over HTTP (goals 48, 65–68): the loaded asset
//! library, the built-in layouts, bounded render caches and the seam for
//! world-derived blocks.
//!
//! Every image is cached by [`RenderKey`] — world seed, anchor (world origin
//! or layout name), the BLAKE3 hash of the layout's JSON, ppsq, grid flag,
//! crop, world grade and catalogue `library_version` — so identical requests
//! give identical bytes, whether cold or cached. The compositor seed derives from the world
//! seed and the anchor ([`key::render_seed`]).

pub mod admit;
pub mod bake;
pub mod bake_dto;
pub mod bake_render;
pub mod bake_routes;
pub mod bake_store;
pub mod block;
pub mod cells;
pub mod dto;
pub mod dungeon;
pub mod dungeon_dto;
pub mod encode;
pub mod images;
pub mod key;
pub mod library_asset;
pub mod library_dto;
mod pool;
pub mod prefetch;
pub mod prefetch_dto;
pub mod pyramid;
mod raw;
pub mod refine_blocks;
pub mod routes;
pub mod rules_dto;
pub mod scene;
pub mod scene_dto;
pub mod splice;
pub mod tokens;
pub mod world_grade;
pub mod world_routes;

pub use images::{encode_webp, tiles_dto_sized};
pub use key::{Anchor, RenderKey};

use crate::cache::ByteLru;
use crate::error::{lock, ServerError, ServerResult};
use axum::body::Bytes;
use block::{BlockSource, PendingBlocks};
use dto::{TacticalLayoutSummary, TacticalLayouts};
use pyramid::Pyramid;
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tektomancer_tactical::{layouts, Library, Rgba, TacticalLayout};

/// Output pixels per square clients may request.
pub const PPSQ_OPTIONS: [u32; 3] = [64, 96, 128];
/// Default output pixels per square.
pub const DEFAULT_PPSQ: u32 = 128;
/// Default `--library` directory, relative to the working directory.
pub const DEFAULT_LIBRARY: &str = "assets/tactical/placeholder";

/// Tactical request limits and cache budgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TacticalLimits {
    /// Largest `POST /render` body, bytes.
    pub max_body_bytes: usize,
    /// Largest layout, in squares.
    pub max_squares: u64,
    /// Largest render, in output pixels.
    pub max_render_px: u64,
    /// Budget for decoded full-resolution renders.
    pub render_cache_bytes: usize,
    /// Budget for decoded tile pyramids.
    pub pyramid_cache_bytes: usize,
    /// Budget for encoded PNGs and for encoded tiles, each.
    pub encoded_cache_bytes: usize,
}

impl Default for TacticalLimits {
    fn default() -> Self {
        Self {
            max_body_bytes: 4 << 20,
            // A 3 x 3-cell window plus its apron (logic/16 §api-tactical;
            // `cells::APRON` = 6): 204 x 204 squares.
            max_squares: 204 * 204,
            // A cell plus its apron at 128 px per square ((64 + 2 * 6) x
            // 128 px a side, about 95 Mpx); larger windows need a smaller
            // ppsq.
            max_render_px: 96 << 20,
            render_cache_bytes: 768 << 20,
            pyramid_cache_bytes: 1 << 30,
            // 160 MiB each since review 3.6-8 (256 before), to admit the
            // tactical pipeline: still about three 128-ppsq cells of tiles,
            // a few cell PNGs and a hundred town JSON bodies.
            encoded_cache_bytes: 160 << 20,
        }
    }
}

impl TacticalLimits {
    /// Worst-case resident bytes: full caches plus one transient render
    /// (RGBA, compositor buffers of about 6 bytes a pixel, and its pyramid)
    /// and one transient encode.
    #[must_use]
    pub fn admitted_bytes(&self) -> u64 {
        let caches = self.render_cache_bytes + self.pyramid_cache_bytes;
        // PNGs, tiles and JSON bodies; the composed-block cache is the
        // pipeline's (`admission::pipeline_bytes`).
        let encoded = 3 * self.encoded_cache_bytes;
        (caches + encoded) as u64
            + self.transient_render_bytes()
            + self.transient_encode_bytes()
            + self.max_body_bytes as u64
    }

    /// Bytes of the one encode in flight (PNG encoding or a pyramid build
    /// run one at a time across both lanes): the render it reads, which the
    /// cache may already have evicted (4 bytes a pixel), and its PNG or
    /// copy plus pyramid levels (about 6 bytes a pixel).
    #[must_use]
    pub const fn transient_encode_bytes(&self) -> u64 {
        self.max_render_px * (4 + 6)
    }

    /// Bytes of one render in flight: RGBA, compositor buffers of about 6
    /// bytes a pixel, and its pyramid.
    #[must_use]
    pub const fn transient_render_bytes(&self) -> u64 {
        self.max_render_px * (4 + 6 + 6)
    }
}

/// An encoded image and its strong ETag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encoded {
    /// PNG or WebP bytes.
    pub bytes: Bytes,
    /// Quoted BLAKE3 prefix of `bytes`.
    pub etag: String,
}

impl Encoded {
    fn new(bytes: Vec<u8>) -> Self {
        let hash = blake3::hash(&bytes).to_hex();
        let etag = format!("\"{}\"", &hash.as_str()[..32]);
        Self {
            bytes: Bytes::from(bytes),
            etag,
        }
    }
}

/// Whether a response came from cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    /// Served from cache.
    Hit,
    /// Rendered or encoded for this request.
    Miss,
}

pub(crate) type TileKey = (RenderKey, u32, u32, u32);

/// The loaded library, built-in layouts, render caches and block source.
pub struct Tactical {
    library: Library,
    world_seed: u64,
    limits: TacticalLimits,
    named: BTreeMap<String, TacticalLayout>,
    blocks: Box<dyn BlockSource>,
    renders: Mutex<ByteLru<RenderKey, Rgba>>,
    pyramids: Mutex<ByteLru<RenderKey, Pyramid>>,
    pngs: Mutex<ByteLru<RenderKey, Encoded>>,
    tiles: Mutex<ByteLru<TileKey, Encoded>>,
    bodies: Mutex<ByteLru<cells::BodyKey, Encoded>>,
    lanes: raw::Lanes,
    /// Where the opt-in world grade reads world-map colours (goal 49).
    tint_source: Option<Arc<tektomancer_midzoom::ReliefWorld>>,
    /// Request-keyed `ETag`s (review 3.6-11).
    etags: crate::etag::Etags,
}

impl std::fmt::Debug for Tactical {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tactical")
            .field("library_version", &self.library_version())
            .field("limits", &self.limits)
            .field("blocks", &self.blocks)
            .finish_non_exhaustive()
    }
}

fn cached<K: Ord + Clone, V>(m: &Mutex<ByteLru<K, V>>, key: &K) -> ServerResult<Option<Arc<V>>> {
    Ok(lock(m)?.get(key))
}

impl Tactical {
    /// Loads and validates the library (or `top:…:bottom` library stack,
    /// see [`tektomancer_tactical::library_stack`]) at `dir` for the world of
    /// `world_seed`.
    ///
    /// # Errors
    /// [`ServerError::Tactical`] when loading or validation fails.
    pub fn open(dir: &Path, world_seed: u64, limits: TacticalLimits) -> ServerResult<Self> {
        let library = Library::load_stack(dir)?;
        // Scale the ground textures for every served ppsq once, up front,
        // instead of in the first render at each (goal 50).
        PPSQ_OPTIONS
            .par_iter()
            .chain(&world_routes::WINDOW_PPSQ)
            .for_each(|&p| {
                let _ = library.texture_set(p);
            });
        let named = layouts::all()
            .into_iter()
            .map(|l| (l.name.clone(), l))
            .collect();
        Ok(Self {
            library,
            world_seed,
            limits,
            named,
            blocks: Box::new(PendingBlocks),
            renders: Mutex::new(ByteLru::new(limits.render_cache_bytes)),
            pyramids: Mutex::new(ByteLru::new(limits.pyramid_cache_bytes)),
            pngs: Mutex::new(ByteLru::new(limits.encoded_cache_bytes)),
            tiles: Mutex::new(ByteLru::new(limits.encoded_cache_bytes)),
            bodies: Mutex::new(ByteLru::new(limits.encoded_cache_bytes)),
            lanes: raw::Lanes::default(),
            tint_source: None,
            etags: crate::etag::Etags::new(&[0; 32], world_seed, ""),
        })
    }

    /// Replaces the limits and cache budgets, emptying the caches: a memory
    /// ceiling fits them once the library is open ([`crate::ceiling`]).
    pub fn set_limits(&mut self, limits: TacticalLimits) {
        self.limits = limits;
        self.renders = Mutex::new(ByteLru::new(limits.render_cache_bytes));
        self.pyramids = Mutex::new(ByteLru::new(limits.pyramid_cache_bytes));
        self.pngs = Mutex::new(ByteLru::new(limits.encoded_cache_bytes));
        self.tiles = Mutex::new(ByteLru::new(limits.encoded_cache_bytes));
        self.bodies = Mutex::new(ByteLru::new(limits.encoded_cache_bytes));
    }

    /// Sets the `ETag`s every response is tagged with.
    pub fn set_etags(&mut self, etags: crate::etag::Etags) {
        self.etags = etags;
    }

    /// The `ETag`s every response is tagged with (review 3.6-11).
    #[must_use]
    pub const fn etags(&self) -> &crate::etag::Etags {
        &self.etags
    }

    /// The `ETag` of `key`'s image (`what`: `png`, or `tile/{z}/{x}/{y}`):
    /// the render's inputs, never its bytes (review 3.6-11).
    #[must_use]
    pub fn key_etag(&self, key: &RenderKey, what: &str) -> String {
        let layout = blake3::Hash::from(key.layout).to_hex();
        let look = format!(
            "{} {} {:?} {}",
            key.ppsq, key.grid, key.crop, key.world_grade
        );
        self.etags.of(what, &[&key.anchor, &layout, &look])
    }

    /// Replaces the block source.
    pub fn set_block_source(&mut self, source: Box<dyn BlockSource>) {
        self.blocks = source;
    }

    /// Configured limits.
    #[must_use]
    pub const fn limits(&self) -> &TacticalLimits {
        &self.limits
    }

    /// Seed of the served world.
    #[must_use]
    pub const fn world_seed(&self) -> u64 {
        self.world_seed
    }

    /// The loaded library.
    #[must_use]
    pub const fn library(&self) -> &Library {
        &self.library
    }

    /// Catalogue `library_version`.
    #[must_use]
    pub fn library_version(&self) -> &str {
        &self.library.catalog.library_version
    }

    /// A built-in layout by name.
    ///
    /// # Errors
    /// [`ServerError::NotFound`] for unknown names.
    pub fn named(&self, name: &str) -> ServerResult<&TacticalLayout> {
        self.named.get(name).ok_or_else(|| {
            ServerError::NotFound(format!(
                "no tactical layout {name:?}; see /v1/tactical/layouts"
            ))
        })
    }

    /// The `/layouts` listing.
    #[must_use]
    pub fn listing(&self) -> TacticalLayouts {
        let layouts = self
            .named
            .values()
            .map(|l| TacticalLayoutSummary {
                name: l.name.clone(),
                width: l.width,
                height: l.height,
                tiles: tiles_dto_sized(l.width, l.height, DEFAULT_PPSQ),
            })
            .collect();
        TacticalLayouts {
            world_seed: self.world_seed.to_string(),
            library_version: self.library_version().to_owned(),
            ppsq_options: PPSQ_OPTIONS.to_vec(),
            default_ppsq: DEFAULT_PPSQ,
            layouts,
        }
    }

    /// The cache key of `layout` anchored at `anchor`, at `ppsq`, with or
    /// without grid.
    ///
    /// # Errors
    /// [`ServerError::Internal`] if the layout cannot be serialised.
    pub fn key(
        &self,
        layout: &TacticalLayout,
        anchor: Anchor,
        ppsq: u32,
        grid: bool,
    ) -> ServerResult<RenderKey> {
        self.key_cropped(layout, anchor, ppsq, grid, None)
    }

    /// As [`Self::key`], keeping only `crop` (`[x, y, w, h]` squares) of
    /// the render.
    ///
    /// # Errors
    /// [`ServerError::Internal`] if the layout cannot be serialised.
    pub fn key_cropped(
        &self,
        layout: &TacticalLayout,
        anchor: Anchor,
        ppsq: u32,
        grid: bool,
        crop: Option<[u32; 4]>,
    ) -> ServerResult<RenderKey> {
        let json = serde_json::to_vec(layout)
            .map_err(|e| ServerError::Internal(format!("layout json: {e}")))?;
        Ok(RenderKey {
            world_seed: self.world_seed,
            anchor,
            layout: *blake3::hash(&json).as_bytes(),
            ppsq,
            grid,
            library_version: self.library_version().to_owned(),
            crop,
            world_grade: false,
        })
    }
}
