//! `continent/overview.bin` — the persisted 1 km grid (feature 02 §Q6).
//!
//! Header: magic, `u32` width, `u32` height. Then `width × height`
//! fixed 22-byte little-endian records, row-major:
//! `height_mm: i32`, `temperature: i16`, `rainfall_mm: u16`,
//! `regime: u8`, `downstream: u8` (0–7 fixed neighbour order,
//! 255 = none), `catchment_km2: u32`, `discharge_l_s: u64`.

use super::{
    need, put_i16, put_i32, put_u16, put_u32, put_u64, take_enum, take_i16, take_i32, take_u16,
    take_u32, take_u64, take_u8,
};
use crate::continent::{ClimateRegime, ContinentCell, ContinentOverview};
use crate::error::FormatError;
use crate::fixed::{DischargeMilli, HeightMm, RainfallMm, TempCentiC};

/// Layer magic.
pub const OVERVIEW_MAGIC: &[u8; 8] = b"ARDAOVR\0";

/// Bytes per cell record.
pub const OVERVIEW_CELL_BYTES: usize = 22;

/// Stored value for "no downstream" in `ContinentCell.downstream` and in
/// `tektomancer-gen`'s direction vectors — shared so the sentinel cannot desync
/// across the crate boundary.
pub const NO_DOWNSTREAM: u8 = 255;

/// Encodes the continent grid.
#[must_use]
pub fn encode_overview(overview: &ContinentOverview) -> Vec<u8> {
    debug_assert_eq!(
        overview.cells.len(),
        overview.width.unsigned_abs() as usize * overview.height.unsigned_abs() as usize,
        "overview cells must fill width x height"
    );
    let count = overview.cells.len();
    let mut out = Vec::with_capacity(16 + count * OVERVIEW_CELL_BYTES);
    out.extend_from_slice(OVERVIEW_MAGIC);
    put_u32(&mut out, u32::try_from(overview.width).unwrap_or(0));
    put_u32(&mut out, u32::try_from(overview.height).unwrap_or(0));
    for c in &overview.cells {
        put_i32(&mut out, c.height.raw());
        put_i16(&mut out, c.temperature.raw());
        put_u16(&mut out, c.rainfall.raw());
        out.push(c.regime as u8);
        out.push(c.downstream.unwrap_or(NO_DOWNSTREAM));
        put_u32(&mut out, c.catchment_km2);
        put_u64(&mut out, c.discharge.raw());
    }
    out
}

/// Decodes the continent grid.
///
/// # Errors
/// - [`FormatError::BadMagic`] when the file is not an overview layer.
/// - [`FormatError::UnexpectedEof`] when the grid runs past the end.
/// - [`FormatError::UnknownDiscriminant`] on a bad regime or direction.
/// - [`FormatError::DimensionsOverflow`] when a declared dimension cannot
///   be represented as the `i32` the rest of the codebase expects.
pub fn decode_overview(path: &str, bytes: &[u8]) -> Result<ContinentOverview, FormatError> {
    if bytes.len() < OVERVIEW_MAGIC.len() || &bytes[..OVERVIEW_MAGIC.len()] != OVERVIEW_MAGIC {
        return Err(FormatError::bad_magic(path, "overview"));
    }
    let mut at = OVERVIEW_MAGIC.len();
    need(path, bytes, at, 8)?;
    let width = take_u32(bytes, &mut at);
    let height = take_u32(bytes, &mut at);
    // File-supplied dimensions saturate like the sum in `need`, so a crafted
    // header can neither wrap past the end-of-file check nor panic.
    let count = (width as usize).saturating_mul(height as usize);
    need(path, bytes, at, count.saturating_mul(OVERVIEW_CELL_BYTES))?;

    let mut cells = Vec::with_capacity(count);
    for _ in 0..count {
        // Fields are read in the order of the stored record.
        cells.push(ContinentCell {
            height: HeightMm::new(take_i32(bytes, &mut at)),
            temperature: TempCentiC::new(take_i16(bytes, &mut at)),
            rainfall: RainfallMm::new(take_u16(bytes, &mut at)),
            regime: take_enum(
                path,
                "climate regime",
                ClimateRegime::from_u8,
                bytes,
                &mut at,
            )?,
            downstream: match take_u8(bytes, &mut at) {
                NO_DOWNSTREAM => None,
                k @ 0..=7 => Some(k),
                k => return Err(FormatError::unknown(path, "downstream direction", k)),
            },
            catchment_km2: take_u32(bytes, &mut at),
            discharge: DischargeMilli::new(take_u64(bytes, &mut at)),
        });
    }
    // Refuse dims this build cannot represent honestly, rather than
    // silently wrapping a `u32::MAX` width into a negative `i32` (the
    // struct's field type — see `ContinentOverview`).
    const I32_MAX_AS_U32: u32 = i32::MAX.unsigned_abs();
    if width > I32_MAX_AS_U32 || height > I32_MAX_AS_U32 {
        return Err(FormatError::DimensionsOverflow {
            path: path.to_owned(),
            width,
            height,
        });
    }
    #[allow(clippy::cast_possible_wrap)] // just refused > i32::MAX above
    Ok(ContinentOverview {
        width: width as i32,
        height: height as i32,
        cells,
    })
}
