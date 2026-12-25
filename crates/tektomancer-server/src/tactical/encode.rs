//! Parallel PNG encoding of tactical renders (goal 50).
//!
//! A 4096² px battle map is 64 MiB of RGBA. The image is cut into strips of
//! [`STRIP_ROWS`] rows; each strip is Paeth-filtered and deflated on its own
//! thread as raw deflate ending in a sync flush, so the strips concatenate
//! into one valid zlib stream (the last strip finishes it). The Adler-32 of
//! the whole stream is combined from the strips'. Strip boundaries depend
//! only on the image size, never on the thread count, so equal pixels give
//! equal bytes.

use crate::error::{ServerError, ServerResult};
use flate2::{Compress, Compression, FlushCompress, Status};
use rayon::prelude::*;

/// Rows per independently compressed strip.
pub const STRIP_ROWS: usize = 64;
/// Adler-32 modulus.
const BASE: u32 = 65_521;

fn image_err(what: impl std::fmt::Display) -> ServerError {
    ServerError::Image(format!("png: {what}"))
}

/// Encodes straight-alpha RGBA8 pixels as a PNG: colour type 2 (RGB) when
/// every pixel is opaque, as painted maps are, else 6 (RGBA); depth 8.
///
/// # Errors
/// [`ServerError::Image`] on a size mismatch or a compressor failure.
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> ServerResult<Vec<u8>> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || rgba.len() != w * 4 * h {
        return Err(image_err("pixel buffer does not match the size"));
    }
    let opaque = rgba
        .par_chunks(1 << 16)
        .all(|c| c.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    let bpp = if opaque { 3 } else { 4 };
    let strips = h.div_ceil(STRIP_ROWS);
    let parts: Vec<ServerResult<(Vec<u8>, u32, usize)>> = (0..strips)
        .into_par_iter()
        .map(|s| {
            let (y0, y1) = (s * STRIP_ROWS, ((s + 1) * STRIP_ROWS).min(h));
            let filtered = filter_rows(rgba, w, bpp, y0, y1);
            let data = deflate(&filtered, s + 1 == strips)?;
            Ok((data, adler32(&filtered), filtered.len()))
        })
        .collect();
    let mut zlib = vec![0x78, 0x01];
    let mut adler = 1u32;
    for p in parts {
        let (data, a, len) = p?;
        zlib.extend_from_slice(&data);
        adler = adler32_combine(adler, a, len);
    }
    zlib.extend_from_slice(&adler.to_be_bytes());
    let mut out = Vec::with_capacity(zlib.len() + 64);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, if opaque { 2 } else { 6 }, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr)?;
    // IDAT chunks of at most 1 MiB, as encoders conventionally write them.
    for part in zlib.chunks(1 << 20) {
        chunk(&mut out, b"IDAT", part)?;
    }
    chunk(&mut out, b"IEND", &[])?;
    Ok(out)
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) -> ServerResult<()> {
    let len = u32::try_from(data.len()).map_err(|_| image_err("chunk too large"))?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = crc32fast::Hasher::new();
    crc.update(kind);
    crc.update(data);
    out.extend_from_slice(&crc.finalize().to_be_bytes());
    Ok(())
}

/// Row `y` of `rgba` packed to `bpp` bytes a pixel (3 drops alpha).
fn packed(rgba: &[u8], w: usize, bpp: usize, y: usize) -> Vec<u8> {
    let row = &rgba[y * w * 4..(y + 1) * w * 4];
    if bpp == 4 {
        return row.to_vec();
    }
    row.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect()
}

/// Rows `y0..y1`, each prefixed by filter type 4 (Paeth) and filtered
/// against the row above (none for row 0).
fn filter_rows(rgba: &[u8], w: usize, bpp: usize, y0: usize, y1: usize) -> Vec<u8> {
    let n = w * bpp;
    let mut out = Vec::with_capacity((y1 - y0) * (n + 1));
    let mut up = (y0 > 0).then(|| packed(rgba, w, bpp, y0 - 1));
    for y in y0..y1 {
        let cur = packed(rgba, w, bpp, y);
        out.push(4);
        for i in 0..n {
            let (a, b, c) = match (&up, i >= bpp) {
                (Some(u), true) => (cur[i - bpp], u[i], u[i - bpp]),
                (Some(u), false) => (0, u[i], 0),
                // Paeth with no row above reduces to Sub.
                (None, true) => (cur[i - bpp], 0, 0),
                (None, false) => (0, 0, 0),
            };
            out.push(cur[i].wrapping_sub(paeth(a, b, c)));
        }
        up = Some(cur);
    }
    out
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (ia, ib, ic) = (i16::from(a), i16::from(b), i16::from(c));
    let p = ia + ib - ic;
    let (pa, pb, pc) = ((p - ia).abs(), (p - ib).abs(), (p - ic).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Raw deflate of `data` at the fastest level, ending with a sync flush
/// (or the final block when `last`).
fn deflate(data: &[u8], last: bool) -> ServerResult<Vec<u8>> {
    let mut c = Compress::new(Compression::fast(), false);
    let mut out = Vec::with_capacity(data.len() / 2 + 1024);
    let flush = if last {
        FlushCompress::Finish
    } else {
        FlushCompress::Sync
    };
    loop {
        if out.len() == out.capacity() {
            out.reserve(out.capacity().max(4096));
        }
        let before = c.total_out();
        let consumed = usize::try_from(c.total_in()).map_err(image_err)?;
        let rest = data.get(consumed..).unwrap_or(&[]);
        let status = c.compress_vec(rest, &mut out, flush).map_err(image_err)?;
        let all_in = usize::try_from(c.total_in()).map_err(image_err)? == data.len();
        // A sync flush is complete once all input is consumed, the
        // compressor stopped short of filling the output and the stream
        // ends on the flush's empty stored block (`00 00 FF FF`). The
        // compressor may return with room to spare before it has written
        // the marker, so room alone is not enough: a strip without its
        // marker corrupts every strip after it.
        let flushed = all_in && out.len() < out.capacity() && out.ends_with(&SYNC_MARKER);
        match status {
            Status::StreamEnd => break,
            _ if !last && flushed => break,
            _ if all_in && out.len() < out.capacity() && c.total_out() == before => {
                // No progress with room to spare: the flush cannot finish.
                return Err(image_err("deflate sync flush did not complete"));
            }
            _ => {}
        }
    }
    Ok(out)
}

/// The tail of a completed sync flush: an empty stored block's lengths.
const SYNC_MARKER: [u8; 4] = [0x00, 0x00, 0xFF, 0xFF];

/// Adler-32 of `data`.
fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    // 5552 bytes keep the sums below 2^32 between reductions.
    for block in data.chunks(5552) {
        for &x in block {
            a += u32::from(x);
            b += a;
        }
        a %= BASE;
        b %= BASE;
    }
    (b << 16) | a
}

/// The Adler-32 of `A ++ B` from those of `A` and `B` (zlib's
/// `adler32_combine`).
fn adler32_combine(a1: u32, a2: u32, len2: usize) -> u32 {
    let rem = u32::try_from(len2 % BASE as usize).unwrap_or(0);
    let mut sum1 = a1 & 0xffff;
    let mut sum2 = u32::try_from(u64::from(rem) * u64::from(sum1) % u64::from(BASE)).unwrap_or(0);
    sum1 += (a2 & 0xffff) + BASE - 1;
    sum2 += (a1 >> 16) + (a2 >> 16) + BASE - rem;
    if sum1 >= BASE {
        sum1 -= BASE;
    }
    if sum1 >= BASE {
        sum1 -= BASE;
    }
    if sum2 >= BASE << 1 {
        sum2 -= BASE << 1;
    }
    if sum2 >= BASE {
        sum2 -= BASE;
    }
    sum1 | (sum2 << 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A standard decoder, checksums on, reads back the pixels: RGB when all
    /// are opaque. Noise fills a strip's compressor more than once, where a
    /// flush marker was once lost.
    #[test]
    fn strips_make_one_valid_png() {
        let mut noise = 0x9E37_79B9_7F4A_7C15_u64;
        for (w, h, channels) in [(1, 1, 4), (7, 3, 3), (130, 64, 4), (2048, 200, 3)] {
            let mut rgba = Vec::new();
            for _ in 0..w * h {
                noise ^= noise << 13;
                noise ^= noise >> 7;
                noise ^= noise << 17;
                let [r, g, b, a, ..] = noise.to_le_bytes();
                rgba.extend([r, g, b, if channels == 3 { 255 } else { a / 2 }]);
            }
            let png = encode_png(w, h, &rgba).unwrap();
            let mut options = png::DecodeOptions::default();
            options.set_ignore_checksums(false);
            let mut reader = png::Decoder::new_with_options(&png[..], options)
                .read_info()
                .unwrap();
            let mut pixels = vec![0; reader.output_buffer_size()];
            let info = reader.next_frame(&mut pixels).unwrap();
            assert_eq!((info.width, info.height), (w, h));
            let kept = rgba.chunks(4).flat_map(|p| &p[..channels]);
            assert!(pixels.iter().eq(kept), "{w}x{h}");
        }
    }

    #[test]
    fn wrong_sizes_are_refused() {
        for (w, h, bytes) in [(2, 2, 15), (0, 2, 0), (2, 0, 0)] {
            assert!(encode_png(w, h, &vec![0; bytes]).is_err(), "{w}x{h}");
        }
    }
}
