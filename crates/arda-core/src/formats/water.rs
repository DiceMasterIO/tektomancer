//! `areas/<ax>_<ay>/water.bin` — stored river and lake forms (logic/02
//! §world-water). Optional: worlds without it (older recipes) load with no
//! forms.
//!
//! Layout, little-endian: magic `ARDAWTR\0`, version `u32` = 1, four `u32`
//! counts (segments, lakes, deltas, dolines), then fixed rows:
//! segment 19 bytes (pattern u8, width dm u32, depth cm u32, belt dm u32,
//! sinuosity ‰ u16, slope ppm u32); lake 2 bytes (origin u8, terminal u8);
//! delta 12 bytes (x u16, y u16, radius m u32, catchment km² u32);
//! doline 8 bytes (x u16, y u16, radius dm u16, depth dm u16).
//!
//! Version 2 (recipe 7, arid basins) has five counts (segments, lakes,
//! deltas, dolines, pans), lake rows of 3 bytes (origin u8, terminal u8,
//! saline u8) and pan rows of 7 bytes (y u16, x0 u16, len u16, kind u8).
//! Earlier recipes keep writing version 1 byte for byte.
//!
//! Version 3 (recipe 9) is version 2 plus a sixth count (thalwegs) and
//! thalweg rows of 12 bytes (x u16, y u16, dx dm i16, dy dm i16, bed mm
//! i32), sorted by `(y, x)` (review 3.2-14).

use super::{
    put_i16, put_i32, put_u16, put_u32, take_enum, take_i16, take_i32, take_u16, take_u32, take_u8,
};
use crate::coords::CellCoord;
use crate::error::FormatError;
use crate::water::{
    AreaWater, ChannelPattern, DeltaForm, Doline, LakeForm, LakeOrigin, PanKind, PanRun,
    SegmentForm, Thalweg,
};

/// Leading bytes of every water-forms layer.
pub const WATER_MAGIC: &[u8; 8] = b"ARDAWTR\0";
/// Layout version written for recipe-6 worlds.
pub const WATER_VERSION: u32 = 1;
/// Layout version with saline flags and playa runs (recipe 7).
pub const WATER_VERSION_ARID: u32 = 2;
/// Layout version with formed thalwegs (recipe 9).
pub const WATER_VERSION_THALWEG: u32 = 3;
const HEADER: usize = 8 + 4 + 16;
const HEADER_V2: usize = HEADER + 4;
const HEADER_V3: usize = HEADER_V2 + 4;
const THALWEG: usize = 12;
const SEGMENT: usize = 19;
const LAKE: usize = 2;
const LAKE_V2: usize = 3;
const DELTA: usize = 12;
const DOLINE: usize = 8;
const PAN: usize = 7;

/// Encodes one area's water forms in layout version 1 (recipe 6). Saline
/// flags and pans are not stored.
#[must_use]
pub fn encode_water(w: &AreaWater) -> Vec<u8> {
    encode(w, WATER_VERSION)
}

/// Encodes one area's water forms in layout version 2 (recipe 7).
#[must_use]
pub fn encode_water_v2(w: &AreaWater) -> Vec<u8> {
    encode(w, WATER_VERSION_ARID)
}

/// Encodes one area's water forms in layout version 3 (recipe 9).
#[must_use]
pub fn encode_water_v3(w: &AreaWater) -> Vec<u8> {
    encode(w, WATER_VERSION_THALWEG)
}

fn encode(w: &AreaWater, version: u32) -> Vec<u8> {
    let v2 = version >= WATER_VERSION_ARID;
    let v3 = version >= WATER_VERSION_THALWEG;
    let mut out = Vec::with_capacity(
        HEADER_V2
            + w.segments.len() * SEGMENT
            + w.lakes.len() * LAKE_V2
            + w.deltas.len() * DELTA
            + w.dolines.len() * DOLINE
            + w.pans.len() * PAN,
    );
    out.extend(WATER_MAGIC);
    put_u32(&mut out, version);
    let mut counts = vec![
        w.segments.len(),
        w.lakes.len(),
        w.deltas.len(),
        w.dolines.len(),
    ];
    if v2 {
        counts.push(w.pans.len());
    }
    if v3 {
        counts.push(w.thalwegs.len());
    }
    for n in counts {
        put_u32(&mut out, u32::try_from(n).unwrap_or(u32::MAX));
    }
    for s in &w.segments {
        out.push(s.pattern as u8);
        put_u32(&mut out, s.bankfull_width_dm);
        put_u32(&mut out, s.bankfull_depth_cm);
        put_u32(&mut out, s.belt_width_dm);
        put_u16(&mut out, s.sinuosity_permille);
        put_u32(&mut out, s.slope_ppm);
    }
    for l in &w.lakes {
        out.push(l.origin as u8);
        out.push(u8::from(l.terminal));
        if v2 {
            out.push(u8::from(l.saline));
        }
    }
    for d in &w.deltas {
        put_u16(&mut out, d.apex.x());
        put_u16(&mut out, d.apex.y());
        put_u32(&mut out, d.radius_m);
        put_u32(&mut out, d.catchment_km2);
    }
    for d in &w.dolines {
        put_u16(&mut out, d.at.x());
        put_u16(&mut out, d.at.y());
        put_u16(&mut out, d.radius_dm);
        put_u16(&mut out, d.depth_dm);
    }
    if v2 {
        for p in &w.pans {
            put_u16(&mut out, p.y);
            put_u16(&mut out, p.x0);
            put_u16(&mut out, p.len);
            out.push(p.kind as u8);
        }
    }
    if v3 {
        for t in &w.thalwegs {
            put_u16(&mut out, t.cell.x());
            put_u16(&mut out, t.cell.y());
            put_i16(&mut out, t.dx_dm);
            put_i16(&mut out, t.dy_dm);
            put_i32(&mut out, t.bed_mm);
        }
    }
    out
}

/// Decodes one area's water forms.
///
/// # Errors
/// Wrong magic or version, truncated or trailing bytes, unknown enum
/// discriminants or out-of-area coordinates.
pub fn decode_water(bytes: &[u8], path: &str) -> Result<AreaWater, FormatError> {
    let eof = |expected: usize| FormatError::eof(path, bytes.len(), expected);
    if bytes.len() < HEADER {
        return Err(eof(HEADER));
    }
    if &bytes[..8] != WATER_MAGIC {
        return Err(FormatError::bad_magic(path, "water"));
    }
    let at = &mut 8;
    let version = take_u32(bytes, at);
    if !(WATER_VERSION..=WATER_VERSION_THALWEG).contains(&version) {
        let value = u16::try_from(version).unwrap_or(u16::MAX);
        return Err(FormatError::unknown(path, "water version", value));
    }
    let v2 = version >= WATER_VERSION_ARID;
    let v3 = version >= WATER_VERSION_THALWEG;
    let (header, lake_row) = match (v2, v3) {
        (_, true) => (HEADER_V3, LAKE_V2),
        (true, false) => (HEADER_V2, LAKE_V2),
        _ => (HEADER, LAKE),
    };
    if bytes.len() < header {
        return Err(eof(header));
    }
    let mut counts = [0_usize; 6];
    let stored = 4 + usize::from(v2) + usize::from(v3);
    for c in counts.iter_mut().take(stored) {
        *c = take_u32(bytes, at) as usize;
    }
    let expected = counts
        .iter()
        .zip([SEGMENT, lake_row, DELTA, DOLINE, PAN, THALWEG])
        .try_fold(header, |sum, (n, row)| sum.checked_add(n.checked_mul(row)?))
        .ok_or_else(|| eof(usize::MAX))?;
    if bytes.len() != expected {
        return Err(eof(expected));
    }
    let unknown = |field: &'static str, value: u8| FormatError::unknown(path, field, value);
    let cell = |x: u16, y: u16| {
        CellCoord::new(x, y).ok_or_else(|| FormatError::unknown(path, "water cell", x.max(y)))
    };
    let mut w = AreaWater::default();
    for _ in 0..counts[0] {
        w.segments.push(SegmentForm {
            pattern: take_enum(path, "channel pattern", ChannelPattern::from_u8, bytes, at)?,
            bankfull_width_dm: take_u32(bytes, at),
            bankfull_depth_cm: take_u32(bytes, at),
            belt_width_dm: take_u32(bytes, at),
            sinuosity_permille: take_u16(bytes, at),
            slope_ppm: take_u32(bytes, at),
        });
    }
    for _ in 0..counts[1] {
        let o = take_u8(bytes, at);
        let t = take_u8(bytes, at);
        if t > 1 {
            return Err(unknown("lake terminal flag", t));
        }
        // Version 1 stores no saline flag: every terminal lake is saline.
        let s = if v2 { take_u8(bytes, at) } else { t };
        if s > 1 {
            return Err(unknown("lake saline flag", s));
        }
        w.lakes.push(LakeForm {
            origin: LakeOrigin::from_u8(o).ok_or_else(|| unknown("lake origin", o))?,
            terminal: t == 1,
            saline: s == 1,
        });
    }
    for _ in 0..counts[2] {
        w.deltas.push(DeltaForm {
            apex: cell(take_u16(bytes, at), take_u16(bytes, at))?,
            radius_m: take_u32(bytes, at),
            catchment_km2: take_u32(bytes, at),
        });
    }
    for _ in 0..counts[3] {
        w.dolines.push(Doline {
            at: cell(take_u16(bytes, at), take_u16(bytes, at))?,
            radius_dm: take_u16(bytes, at),
            depth_dm: take_u16(bytes, at),
        });
    }
    for _ in 0..counts[4] {
        let (y, x0, len) = (
            take_u16(bytes, at),
            take_u16(bytes, at),
            take_u16(bytes, at),
        );
        let k = take_u8(bytes, at);
        if len == 0 || u32::from(x0) + u32::from(len) > u32::from(crate::AREA_CELLS) {
            return Err(unknown(
                "pan run",
                u8::try_from(len.min(255)).unwrap_or(255),
            ));
        }
        cell(x0, y)?;
        w.pans.push(PanRun {
            y,
            x0,
            len,
            kind: PanKind::from_u8(k).ok_or_else(|| unknown("pan kind", k))?,
        });
    }
    if w.pans
        .windows(2)
        .any(|p| (p[0].y, p[0].x0) >= (p[1].y, p[1].x0))
    {
        return Err(unknown("pan run order", 0));
    }
    for _ in 0..counts[5] {
        let (x, y) = (take_u16(bytes, at), take_u16(bytes, at));
        let (dx_dm, dy_dm) = (take_i16(bytes, at), take_i16(bytes, at));
        let bed_mm = take_i32(bytes, at);
        if dx_dm.abs() > 500 || dy_dm.abs() > 500 {
            return Err(unknown("thalweg offset", 0));
        }
        w.thalwegs.push(Thalweg {
            cell: cell(x, y)?,
            dx_dm,
            dy_dm,
            bed_mm,
        });
    }
    if w.thalwegs
        .windows(2)
        .any(|t| (t[0].cell.y(), t[0].cell.x()) >= (t[1].cell.y(), t[1].cell.x()))
    {
        return Err(unknown("thalweg order", 0));
    }
    Ok(w)
}
