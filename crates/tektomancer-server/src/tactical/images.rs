//! The images served from a render: its PNG, its tile pyramid and the
//! pyramid's WebP tiles, each cached and built once at a time (`raw.rs`),
//! with the pyramid geometry, stage timing and WebP encoding they share.

use super::dto::TacticalTilesDto;
use super::pyramid::{self, Pyramid, TACTICAL_TILE_PX};
use super::raw::Lane;
use super::{cached, encode, Encoded, Hit, RenderKey, Tactical};
use crate::error::{lock, ServerError, ServerResult};
use std::sync::Arc;
use std::time::Instant;
use tektomancer_tactical::{Rgba, TacticalLayout};

impl Tactical {
    /// The PNG of `layout`.
    ///
    /// # Errors
    /// Limits, layout validation, render or encoding failures.
    pub fn png(
        &self,
        layout: &TacticalLayout,
        key: &RenderKey,
    ) -> ServerResult<(Arc<Encoded>, Hit)> {
        if let Some(hit) = cached(&self.pngs, key)? {
            return Ok((hit, Hit::Hit));
        }
        let value = self.lanes.pngs.run(
            key,
            || cached(&self.pngs, key),
            || {
                let img = self.raw(key, layout, Lane::Request)?;
                crate::flight::check()?;
                let slot = self.lanes.encode_slot()?;
                let start = Instant::now();
                let encoded = Encoded::new(encode::encode_png(img.width, img.height, &img.data)?);
                drop(slot);
                stage("png encode", &img, start);
                let bytes = encoded.bytes.len();
                Ok(lock(&self.pngs)?.insert(key.clone(), Arc::new(encoded), bytes))
            },
        )?;
        Ok((value, Hit::Miss))
    }

    /// The tile pyramid of `layout`, its render made in `lane`.
    pub(super) fn pyramid(
        &self,
        layout: &TacticalLayout,
        key: &RenderKey,
        lane: Lane,
    ) -> ServerResult<Arc<Pyramid>> {
        self.lanes.pyramids.run(
            key,
            || cached(&self.pyramids, key),
            || {
                let img = self.raw(key, layout, lane)?;
                crate::flight::check()?;
                let slot = self.lanes.encode_slot()?;
                let start = Instant::now();
                self.lanes.count_pyramid();
                let p = Pyramid::build(Arc::clone(&img));
                drop(slot);
                stage("pyramid", &img, start);
                let bytes = p.bytes();
                let p = lock(&self.pyramids)?.insert(key.clone(), Arc::new(p), bytes);
                // The pyramid holds the render now (review 3.6-5).
                lock(&self.renders)?.remove(key);
                Ok(p)
            },
        )
    }

    /// Tile `(z, x, y)` of `layout` as lossless WebP.
    ///
    /// # Errors
    /// [`ServerError::NotFound`] outside the pyramid, or render failures.
    pub fn tile(
        &self,
        layout: &TacticalLayout,
        key: &RenderKey,
        (z, x, y): (u32, u32, u32),
    ) -> ServerResult<(Arc<Encoded>, Hit)> {
        let tkey = (key.clone(), z, x, y);
        if let Some(hit) = cached(&self.tiles, &tkey)? {
            return Ok((hit, Hit::Hit));
        }
        let (sw, sh) = key
            .crop
            .map_or((layout.width, layout.height), |c| (c[2], c[3]));
        let (w, h) = (sw.saturating_mul(key.ppsq), sh.saturating_mul(key.ppsq));
        let top = pyramid::max_zoom(w, h);
        let (cols, rows) = pyramid::tile_grid(w, h, top, z.min(top));
        if z > top || x >= cols || y >= rows {
            return Err(pyramid::outside((z, x, y), top));
        }
        let value = self.lanes.tiles.run(
            &tkey,
            || cached(&self.tiles, &tkey),
            || {
                let rgba = self.pyramid(layout, key, Lane::Request)?.tile(z, x, y)?;
                crate::flight::check()?;
                let encoded = Encoded::new(encode_webp(&rgba, TACTICAL_TILE_PX)?);
                let bytes = encoded.bytes.len();
                Ok(lock(&self.tiles)?.insert(tkey.clone(), Arc::new(encoded), bytes))
            },
        )?;
        Ok((value, Hit::Miss))
    }
}

/// Pyramid geometry of a `w × h`-square render at `ppsq`.
#[must_use]
pub fn tiles_dto_sized(w_sq: u32, h_sq: u32, ppsq: u32) -> TacticalTilesDto {
    let (w, h) = (w_sq.saturating_mul(ppsq), h_sq.saturating_mul(ppsq));
    TacticalTilesDto {
        tile_px: TACTICAL_TILE_PX,
        ppsq,
        image_width_px: w,
        image_height_px: h,
        max_zoom: pyramid::max_zoom(w, h),
        format: "webp".into(),
    }
}

/// Logs one pipeline stage's duration to stderr.
pub(super) fn stage(what: &str, img: &Rgba, start: Instant) {
    let ms = start.elapsed().as_secs_f64() * 1e3;
    eprintln!(
        "tektomancer-server tactical   {what} {}x{} px {ms:.3} ms",
        img.width, img.height
    );
}

/// Encodes a square RGBA tile as lossless WebP (image-webp, pure Rust).
///
/// # Errors
/// [`ServerError::Image`] on encoder failure or a size mismatch.
pub fn encode_webp(rgba: &[u8], edge: u32) -> ServerResult<Vec<u8>> {
    if rgba.len() != edge as usize * edge as usize * 4 {
        return Err(ServerError::Image("webp tile has the wrong size".into()));
    }
    let mut out = Vec::new();
    image_webp::WebPEncoder::new(&mut out)
        .encode(rgba, edge, edge, image_webp::ColorType::Rgba8)
        .map_err(|e| ServerError::Image(format!("webp: {e}")))?;
    Ok(out)
}
