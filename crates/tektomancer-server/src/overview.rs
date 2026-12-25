//! Cached overview renders and the slippy tile pyramid cut from one of them.
//!
//! Renders reuse `tektomancer_midzoom::export::export_overview` byte for byte, with the
//! society layer (land use, roads, settlements) unless asked not to, and
//! the political layer (realm edge bands and borders) when asked for; one
//! render runs at a time so peak memory stays that of a single export.

mod options;
pub mod routes;

pub use options::{Overlay, Style, TileFormat};

use crate::cache::{cached, ByteLru};
use crate::dto::TilePyramidDto;
use crate::error::{lock, ServerError, ServerResult};
use crate::query::WorldQuery;
use crate::tiles::{self, Rgb, TILE_PX};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tektomancer::ImageQuality;

/// Overview limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverviewLimits {
    /// Largest `/overview.png` long edge a client may request, pixels.
    pub max_quality_px: u32,
    /// Square pyramid base, pixels (`256 · 2^max_zoom`).
    pub tile_base_px: u32,
    /// Byte budget for cached overview PNGs and tiles, each.
    pub cache_bytes: usize,
}

impl Default for OverviewLimits {
    fn default() -> Self {
        Self {
            max_quality_px: 8192,
            tile_base_px: 4096,
            // 128 MiB each since the server-startup fix (256 MiB before),
            // to admit a default-size world's society files and town plans.
            cache_bytes: 128 << 20,
        }
    }
}

/// Largest `/overview.png` long edge that can carry `?labels=1` (the image
/// is decoded to RGBA whole to draw the names).
pub const LABEL_MAX_QUALITY_PX: u32 = 4096;

/// Default `/overview.png` long edge.
pub const DEFAULT_QUALITY_PX: u32 = 2048;

/// Cache identity of an encoded overview tile:
/// `(z, x, y, format, style, labelled, overlay)`.
type TileKey = (u32, u32, u32, TileFormat, Style, bool, Overlay);

/// Cache identity of an overview PNG: `(quality, style, overlay, labelled)`.
type PngKey = (u32, Style, Overlay, bool);

/// Cache identity of a decoded pyramid base: `(style, overlay)`.
type BaseKey = (Style, Overlay);

/// Overview renders, the decoded pyramid base and cut tiles, all bounded.
pub struct Overview {
    limits: OverviewLimits,
    pyramid: TilePyramidDto,
    pngs: Mutex<ByteLru<PngKey, Vec<u8>>>,
    tiles: Mutex<ByteLru<TileKey, Vec<u8>>>,
    /// Decoded pyramid bases by look (oblique is goal 24).
    base: Mutex<std::collections::BTreeMap<BaseKey, Arc<Rgb>>>,
    render: Mutex<()>,
    labels: std::sync::OnceLock<Arc<tektomancer_midzoom::labels::Labeler>>,
}

impl Overview {
    /// Validates limits against the world's area grid.
    ///
    /// # Errors
    /// Invalid pyramid base or quality limits.
    pub fn new(query: &WorldQuery, limits: OverviewLimits) -> ServerResult<Self> {
        let max_zoom = tiles::max_zoom(limits.tile_base_px)?;
        let m = query.world().manifest();
        let (image_width_px, image_height_px) = ImageQuality::new(limits.tile_base_px)
            .and_then(|q| q.overview_dimensions(m.areas_wide, m.areas_high))
            .map_err(|e| ServerError::BadRequest(format!("tile base: {e}")))?;
        ImageQuality::new(limits.max_quality_px)
            .map_err(|e| ServerError::BadRequest(format!("max overview quality: {e}")))?;
        Ok(Self {
            limits,
            pyramid: TilePyramidDto {
                tile_px: TILE_PX,
                max_zoom,
                base_px: limits.tile_base_px,
                image_width_px,
                image_height_px,
                relief_max_zoom: max_zoom,
            },
            pngs: Mutex::new(ByteLru::new(limits.cache_bytes)),
            tiles: Mutex::new(ByteLru::new(limits.cache_bytes)),
            base: Mutex::new(std::collections::BTreeMap::new()),
            render: Mutex::new(()),
            labels: std::sync::OnceLock::new(),
        })
    }

    /// Shares the gazetteer's labels (set up by the relief levels); overview
    /// tiles then carry names unless asked not to.
    pub fn set_labels(&self, labels: Arc<tektomancer_midzoom::labels::Labeler>) {
        let _ = self.labels.set(labels);
    }

    /// Pyramid geometry.
    #[must_use]
    pub const fn pyramid(&self) -> TilePyramidDto {
        self.pyramid
    }

    /// Parses and bounds a `quality` query value (pixels or `NK`).
    ///
    /// Only the [`quality_ladder`] is served: every distinct quality is a
    /// full render, so an open range let one client keep the renderer busy
    /// with endless cache misses (review round 1 #16).
    ///
    /// # Errors
    /// [`ServerError::BadRequest`] outside 512 px..=`max_quality_px` or off
    /// the ladder.
    pub fn quality(&self, text: Option<&str>) -> ServerResult<u32> {
        let px = match text {
            None => DEFAULT_QUALITY_PX,
            Some(t) => t
                .parse::<ImageQuality>()
                .map_err(|e| ServerError::BadRequest(format!("quality {t:?}: {e}")))?
                .pixels(),
        };
        if px > self.limits.max_quality_px {
            return Err(ServerError::BadRequest(format!(
                "quality {px} exceeds this server's limit of {}",
                self.limits.max_quality_px
            )));
        }
        let ladder = quality_ladder(self.limits.max_quality_px);
        if !ladder.contains(&px) {
            return Err(ServerError::BadRequest(format!(
                "quality {px} is not one of {ladder:?} (512 doubling up to this server's limit)"
            )));
        }
        Ok(px)
    }

    /// What a render carries: `requested` is the `overlay` query; absent,
    /// the society layer when the world has `society/`, else none. The
    /// oblique look never carries a layer.
    ///
    /// # Errors
    /// [`ServerError::BadRequest`] when `society` or `political` is asked
    /// of a world that has no society, or of the oblique look.
    pub fn overlay(
        query: &WorldQuery,
        style: Style,
        requested: Option<Overlay>,
    ) -> ServerResult<Overlay> {
        let has = tektomancer_midzoom::export::has_society(query.world());
        match requested {
            Some(Overlay::None) => Ok(Overlay::None),
            None if has && style != Style::AtlasOblique => Ok(Overlay::Society),
            None => Ok(Overlay::None),
            Some(_) if style == Style::AtlasOblique => Err(ServerError::BadRequest(
                "overlay=society or political cannot be combined with the oblique look".into(),
            )),
            Some(_) if !has => Err(ServerError::BadRequest(
                "this world has no society files; run `tektomancer settle` or use overlay=none"
                    .into(),
            )),
            Some(layer) => Ok(layer),
        }
    }

    /// The overview PNG at `quality_px`, rendering on a cache miss; `overlay`
    /// (from [`Self::overlay`]) picks the layers painted over the terrain.
    /// `labels` (opt-in, `?labels=1`) then draws the gazetteer's names on
    /// the finished image, at most [`LABEL_MAX_QUALITY_PX`] on the long edge:
    /// the image is decoded whole to draw them.
    ///
    /// # Errors
    /// Render, write or read failures; [`ServerError::BadRequest`] for names
    /// on a world without a gazetteer, on the oblique look, or above the
    /// size limit.
    pub fn png(
        &self,
        query: &WorldQuery,
        quality_px: u32,
        (style, overlay): (Style, Overlay),
        labels: bool,
    ) -> ServerResult<Arc<Vec<u8>>> {
        if !labels {
            return self.png_plain(query, quality_px, (style, overlay));
        }
        let labeler = self.label_source(quality_px, style)?;
        let key = (quality_px, style, overlay, true);
        cached(&self.pngs, key, Vec::len, || {
            let plain = self.png_plain(query, quality_px, (style, overlay))?;
            let rgb = tiles::decode_rgb(&plain)?;
            let (width, height) = (rgb.width, rgb.height);
            let (w, h) = (width as usize, height as usize);
            let mut rgba = Vec::new();
            rgba.try_reserve_exact(w * h * 4)
                .map_err(|_| ServerError::ResourceLimit("overview labels".into()))?;
            for p in rgb.pixels.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
            drop(rgb);
            let level = labeler.level_for_width(width);
            labeler.draw_rgba(&level, (0, 0), (w, h), &mut rgba);
            tiles::encode_rgba(width, height, &rgba)
        })
    }

    /// The labels an opt-in names request draws, or why it cannot.
    fn label_source(
        &self,
        quality_px: u32,
        style: Style,
    ) -> ServerResult<&Arc<tektomancer_midzoom::labels::Labeler>> {
        if style == Style::AtlasOblique {
            return Err(ServerError::BadRequest(
                "labels=1 cannot be combined with the oblique look".into(),
            ));
        }
        if quality_px > LABEL_MAX_QUALITY_PX {
            return Err(ServerError::BadRequest(format!(
                "labels=1 serves quality up to {LABEL_MAX_QUALITY_PX} px"
            )));
        }
        self.labels
            .get()
            .ok_or_else(|| ServerError::BadRequest("this world has no gazetteer to label".into()))
    }

    fn png_plain(
        &self,
        query: &WorldQuery,
        quality_px: u32,
        (style, overlay): (Style, Overlay),
    ) -> ServerResult<Arc<Vec<u8>>> {
        let key = (quality_px, style, overlay, false);
        if let Some(hit) = lock(&self.pngs)?.get(&key) {
            return Ok(hit);
        }
        let _one_at_a_time = lock(&self.render)?;
        cached(&self.pngs, key, Vec::len, || {
            render(query, quality_px, (style, overlay))
        })
    }

    fn base(&self, query: &WorldQuery, look: BaseKey) -> ServerResult<Arc<Rgb>> {
        if let Some(base) = lock(&self.base)?.get(&look) {
            return Ok(Arc::clone(base));
        }
        let png = self.png_plain(query, self.limits.tile_base_px, look)?;
        let rgb = Arc::new(tiles::decode_rgb(&png)?);
        let mut slots = lock(&self.base)?;
        Ok(Arc::clone(slots.entry(look).or_insert(rgb)))
    }

    /// Slippy tile `(z, x, y)` as a 256 px RGBA PNG or lossless WebP. Both
    /// encode the same pixels. `style` and `overlay` pick the pyramid: the
    /// default or the oblique look (goal 24, opt-in), plain, with the
    /// society layer or with the political layer. `labels` draws the
    /// gazetteer's names when the world has them; the oblique pyramid never
    /// carries labels (its ground is shifted).
    ///
    /// # Errors
    /// [`ServerError::NotFound`] outside the pyramid; render or encode failures.
    pub fn tile(
        &self,
        query: &WorldQuery,
        (z, x, y): (u32, u32, u32),
        (format, style, labels, overlay): (TileFormat, Style, bool, Overlay),
    ) -> ServerResult<Arc<Vec<u8>>> {
        let labeler = self
            .labels
            .get()
            .filter(|_| labels && style != Style::AtlasOblique);
        let key = (z, x, y, format, style, labeler.is_some(), overlay);
        tiles::check(self.pyramid.max_zoom, z, x, y)?;
        cached(&self.tiles, key, Vec::len, || {
            let base = self.base(query, (style, overlay))?;
            let mut rgba = tiles::cut(&base, self.pyramid.max_zoom, z, x, y)?;
            if let Some(l) = labeler {
                let origin = (i64::from(x) * 256, i64::from(y) * 256);
                let level = l.level(u8::try_from(z).unwrap_or(u8::MAX));
                l.draw_rgba(&level, origin, (256, 256), &mut rgba);
            }
            match format {
                TileFormat::Png => tiles::encode_rgba(TILE_PX, TILE_PX, &rgba),
                TileFormat::Webp => crate::tactical::images::encode_webp(&rgba, TILE_PX),
            }
        })
    }
}

/// Removes a scratch directory when dropped.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Creates a fresh, empty scratch directory `<parent>/<stem>-<n>`.
///
/// The name is predictable and the temp directory shared, so the directory
/// must be new: `create_dir` refuses anything already there (another
/// user's directory or a planted symlink), and the next name is tried.
fn scratch_in(parent: &Path, stem: &str, next: &AtomicU64) -> ServerResult<Scratch> {
    for _ in 0..64 {
        let path = parent.join(format!("{stem}-{}", next.fetch_add(1, Ordering::Relaxed)));
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(Scratch(path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(ServerError::Internal(format!("scratch dir: {e}"))),
        }
    }
    Err(ServerError::Internal(
        "scratch dir: no free name after 64 tries".into(),
    ))
}

fn render(
    query: &WorldQuery,
    quality_px: u32,
    (style, overlay): (Style, Overlay),
) -> ServerResult<Vec<u8>> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let quality = ImageQuality::new(quality_px)
        .map_err(|e| ServerError::BadRequest(format!("quality: {e}")))?;
    let stem = format!("tektomancer-server-{}", std::process::id());
    let dir = scratch_in(&std::env::temp_dir(), &stem, &NEXT)?;
    let path = tektomancer_midzoom::export::export_overview(
        query.world(),
        &dir.0,
        quality,
        (style.map_style(), style.look()),
        overlay.mode(),
    )?;
    std::fs::read(&path).map_err(|e| ServerError::Internal(format!("reading render: {e}")))
}

impl std::fmt::Debug for Overview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Overview")
            .field("limits", &self.limits)
            .field("pyramid", &self.pyramid)
            .finish_non_exhaustive()
    }
}

/// The overview qualities served: 512 px doubling up to `max_px`, plus
/// `max_px` itself when it is not on that ladder (at most a dozen renders
/// per style).
#[must_use]
pub fn quality_ladder(max_px: u32) -> Vec<u32> {
    let mut out: Vec<u32> = std::iter::successors(Some(512_u32), |q| q.checked_mul(2))
        .take_while(|&q| q <= max_px)
        .collect();
    if out.last() != Some(&max_px) && max_px >= 512 {
        out.push(max_px);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::temp::Temp;

    #[test]
    fn qualities_double_up_to_the_limit() {
        assert_eq!(quality_ladder(8_192), [512, 1_024, 2_048, 4_096, 8_192]);
        assert_eq!(quality_ladder(3_000), [512, 1_024, 2_048, 3_000]);
        assert_eq!(quality_ladder(512), [512]);
        assert!(quality_ladder(511).is_empty());
    }

    /// The temporary directory is shared, so another user may have planted a
    /// link at the next name.
    #[test]
    #[cfg(unix)]
    fn scratch_directories_are_new() {
        let parent = Temp::new();
        let victim = Temp::new();
        std::os::unix::fs::symlink(&*victim, parent.join("s-0")).unwrap();
        let scratch = scratch_in(&parent, "s", &AtomicU64::new(0)).unwrap();
        assert_eq!(scratch.0, parent.join("s-1"));
        std::fs::write(scratch.0.join("render.png"), b"x").unwrap();
        drop(scratch);
        assert!(!parent.join("s-1").exists());
        assert_eq!(std::fs::read_dir(&*victim).unwrap().count(), 0);
        for n in 0..64 {
            let _ = std::fs::create_dir(parent.join(format!("s-{n}")));
        }
        assert!(scratch_in(&parent, "s", &AtomicU64::new(0)).is_err());
    }
}
