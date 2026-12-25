//! Pure image helpers for the overview slippy pyramid.
//!
//! Pyramid: the overview image sits at the top-left of a square of
//! `tile_px << max_zoom` pixels; the rest is transparent. Zoom `z` has
//! `2^z × 2^z` tiles, each a box-filtered `2^(max_zoom − z)` reduction.

use crate::error::{ServerError, ServerResult};

/// Tile edge in pixels.
pub const TILE_PX: u32 = 256;

/// Decoded 8-bit RGB raster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgb {
    /// Columns.
    pub width: u32,
    /// Rows.
    pub height: u32,
    /// Row-major RGB triples.
    pub pixels: Vec<u8>,
}

/// Deepest zoom for a square base of `base_px`, which must be `TILE_PX · 2^k` with k ≥ 1.
///
/// # Errors
/// [`ServerError::BadRequest`] for any other size.
pub fn max_zoom(base_px: u32) -> ServerResult<u32> {
    if base_px < 2 * TILE_PX
        || !base_px.is_multiple_of(TILE_PX)
        || !(base_px / TILE_PX).is_power_of_two()
    {
        return Err(ServerError::BadRequest(format!(
            "tile base {base_px} px must be 256 × a power of two, at least 512"
        )));
    }
    Ok((base_px / TILE_PX).trailing_zeros())
}

/// Decodes an 8-bit RGB or RGBA PNG to RGB.
///
/// # Errors
/// [`ServerError::Image`] for undecodable or unsupported images.
pub fn decode_rgb(png_bytes: &[u8]) -> ServerResult<Rgb> {
    let image = |e: String| ServerError::Image(e);
    let mut reader = png::Decoder::new(png_bytes)
        .read_info()
        .map_err(|e| image(e.to_string()))?;
    let mut buf = Vec::new();
    buf.try_reserve_exact(reader.output_buffer_size())
        .map_err(|_| ServerError::ResourceLimit("overview decode".into()))?;
    buf.resize(reader.output_buffer_size(), 0);
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| image(e.to_string()))?;
    if info.bit_depth != png::BitDepth::Eight {
        return Err(image("overview is not 8-bit".into()));
    }
    buf.truncate(info.buffer_size());
    let pixels = match info.color_type {
        png::ColorType::Rgb => buf,
        png::ColorType::Rgba => buf
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect(),
        other => return Err(image(format!("unsupported overview colour type {other:?}"))),
    };
    Ok(Rgb {
        width: info.width,
        height: info.height,
        pixels,
    })
}

/// Encodes an RGBA tile with fixed settings, so equal pixels give equal bytes.
///
/// # Errors
/// [`ServerError::Image`] on encoder failure.
pub fn encode_rgba(width: u32, height: u32, rgba: &[u8]) -> ServerResult<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Default);
        encoder.set_filter(png::FilterType::NoFilter);
        let mut writer = encoder
            .write_header()
            .map_err(|e| ServerError::Image(e.to_string()))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| ServerError::Image(e.to_string()))?;
    }
    Ok(out)
}

/// Refuses a tile outside a pyramid of depth `max_zoom`.
///
/// # Errors
/// [`ServerError::NotFound`].
pub fn check(max_zoom: u32, z: u32, x: u32, y: u32) -> ServerResult<()> {
    if z > max_zoom || x >= (1 << z) || y >= (1 << z) {
        return Err(ServerError::NotFound(format!(
            "tile {z}/{x}/{y} is outside the pyramid (zoom 0..={max_zoom})"
        )));
    }
    Ok(())
}

/// Cuts tile `(z, x, y)` from `base` in a pyramid of depth `max_zoom`, as RGBA.
///
/// Each output pixel averages the image pixels of its `f × f` source block
/// (integer, round half up); alpha is the covered fraction of the block.
///
/// # Errors
/// [`ServerError::NotFound`] for tiles outside the pyramid.
pub fn cut(base: &Rgb, max_zoom: u32, z: u32, x: u32, y: u32) -> ServerResult<Vec<u8>> {
    check(max_zoom, z, x, y)?;
    let f = 1_u64 << (max_zoom - z);
    let block = f * f;
    let tile = u64::from(TILE_PX);
    let (w, h) = (u64::from(base.width), u64::from(base.height));
    let mut out = Vec::with_capacity((TILE_PX * TILE_PX * 4) as usize);
    for py in 0..tile {
        let sy0 = (u64::from(y) * tile + py) * f;
        for px in 0..tile {
            let sx0 = (u64::from(x) * tile + px) * f;
            let (mut sum, mut count) = ([0_u64; 3], 0_u64);
            for sy in sy0..(sy0 + f).min(h) {
                let row = sy * w;
                for sx in sx0..(sx0 + f).min(w) {
                    let i = usize::try_from((row + sx) * 3).unwrap_or(usize::MAX);
                    if let Some(p) = base.pixels.get(i..i + 3) {
                        sum[0] += u64::from(p[0]);
                        sum[1] += u64::from(p[1]);
                        sum[2] += u64::from(p[2]);
                        count += 1;
                    }
                }
            }
            let avg = |s: u64| {
                (s + count / 2)
                    .checked_div(count)
                    .map_or(0, |v| u8::try_from(v).unwrap_or(u8::MAX))
            };
            let alpha = u8::try_from((255 * count + block / 2) / block).unwrap_or(u8::MAX);
            out.extend_from_slice(&[avg(sum[0]), avg(sum[1]), avg(sum[2]), alpha]);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pyramid_doubles_from_one_tile() {
        let depth = |px| max_zoom(px).ok();
        assert_eq!([512, 1_024, 4_096].map(depth), [Some(1), Some(2), Some(4)]);
        assert_eq!([0, 256, 768, 1_000].map(depth), [None; 4]);
    }

    /// A 3 x 1 image in a 512 px pyramid: the deepest level copies it, the
    /// one above averages blocks of 2 x 2, whose alpha is the part covered.
    #[test]
    fn a_tile_averages_what_the_image_covers() {
        let pixels = vec![10, 0, 0, 21, 100, 1, 200, 0, 0];
        let base = Rgb {
            width: 3,
            height: 1,
            pixels,
        };
        let row = |z| cut(&base, 1, z, 0, 0).unwrap()[..16].to_vec();
        let copied = [10, 0, 0, 255, 21, 100, 1, 255, 200, 0, 0, 255, 0, 0, 0, 0];
        assert_eq!(row(1), copied);
        assert_eq!(row(0)[..12], [16, 50, 1, 128, 200, 0, 0, 64, 0, 0, 0, 0]);
    }

    #[test]
    fn only_eight_bit_colour_decodes() {
        let encode = |colour, depth, data: &[u8]| {
            let mut out = Vec::new();
            let mut encoder = png::Encoder::new(&mut out, 1, 1);
            encoder.set_color(colour);
            encoder.set_depth(depth);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(data)
                .unwrap();
            decode_rgb(&out).map(|image| image.pixels)
        };
        use png::{BitDepth::Eight, BitDepth::Sixteen, ColorType::*};
        assert_eq!(encode(Rgb, Eight, &[1, 2, 3]).unwrap(), [1, 2, 3]);
        assert_eq!(encode(Rgba, Eight, &[1, 2, 3, 4]).unwrap(), [1, 2, 3]);
        assert!(encode(Grayscale, Eight, &[1]).is_err());
        assert!(encode(Rgb, Sixteen, &[0; 6]).is_err() && decode_rgb(b"no png").is_err());
    }
}
