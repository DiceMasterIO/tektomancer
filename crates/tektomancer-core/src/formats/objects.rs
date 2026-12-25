//! Area format-4 API and the retained continent object codec.
//! Unknown continent sections retain their length-bounded additive contract.
pub use super::area_objects_v4::{
    decode_objects, decode_objects_with_limits, encode_objects, encode_objects_with_limits,
    ObjectsFormatError, ObjectsLimits, OBJECTS_MAGIC,
};
use super::{need, put_u16, put_u32, put_u64, take_u16, take_u32, take_u64};
use crate::continent::{ContinentObjects, ContinentRiver};
use crate::coords::KmCoord;
use crate::error::FormatError;
use crate::fixed::DischargeMilli;

/// Container magic for `continent/objects.bin`.
pub const CONTINENT_OBJECTS_MAGIC: &[u8; 8] = b"ARDACOB\0";

const KIND_CONTINENT_RIVERS: u16 = 1;

fn put_km_course(out: &mut Vec<u8>, course: &[KmCoord]) {
    put_u32(out, u32::try_from(course.len()).unwrap_or(u32::MAX));
    for c in course {
        put_u16(out, c.x);
        put_u16(out, c.y);
    }
}

fn take_km_course(path: &str, src: &[u8], at: &mut usize) -> Result<Vec<KmCoord>, FormatError> {
    need(path, src, *at, 4)?;
    let n = take_u32(src, at) as usize;
    need(path, src, *at, n.saturating_mul(4))?;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let x = take_u16(src, at);
        let y = take_u16(src, at);
        out.push(KmCoord::new(x, y));
    }
    Ok(out)
}

/// Encodes the continent object lists.
#[must_use]
pub fn encode_continent_objects(objects: &ContinentObjects) -> Vec<u8> {
    let mut rivers = Vec::new();
    for r in &objects.rivers {
        put_u16(&mut rivers, r.id);
        put_u32(&mut rivers, r.catchment_km2);
        put_u64(&mut rivers, r.discharge.raw());
        put_u16(&mut rivers, r.feeds.unwrap_or(0));
        put_km_course(&mut rivers, &r.course);
    }
    let mut out = Vec::with_capacity(CONTINENT_OBJECTS_MAGIC.len() + 12 + rivers.len());
    out.extend_from_slice(CONTINENT_OBJECTS_MAGIC);
    put_u16(&mut out, 1);
    put_u16(&mut out, KIND_CONTINENT_RIVERS);
    put_u32(
        &mut out,
        u32::try_from(objects.rivers.len()).unwrap_or(u32::MAX),
    );
    put_u32(&mut out, u32::try_from(rivers.len()).unwrap_or(u32::MAX));
    out.extend_from_slice(&rivers);
    out
}

/// Decodes the continent object lists.
///
/// # Errors
/// Same classes as [`decode_objects`], against the continent magic.
pub fn decode_continent_objects(path: &str, bytes: &[u8]) -> Result<ContinentObjects, FormatError> {
    let magic_len = CONTINENT_OBJECTS_MAGIC.len();
    if bytes.len() < magic_len || &bytes[..magic_len] != CONTINENT_OBJECTS_MAGIC {
        return Err(FormatError::bad_magic(path, "continent objects"));
    }
    let mut at = magic_len;
    need(path, bytes, at, 2)?;
    let sections = take_u16(bytes, &mut at);
    let mut out = ContinentObjects::empty();
    for _ in 0..sections {
        need(path, bytes, at, 10)?;
        let kind = take_u16(bytes, &mut at);
        let record_ct = take_u32(bytes, &mut at) as usize;
        let byte_len = take_u32(bytes, &mut at) as usize;
        need(path, bytes, at, byte_len)?;
        let end = at + byte_len;
        if kind == KIND_CONTINENT_RIVERS {
            let section = &bytes[at..end];
            let mut local = 0;
            for _ in 0..record_ct {
                need(path, section, local, 16)?;
                let id = take_u16(section, &mut local);
                let catchment_km2 = take_u32(section, &mut local);
                let discharge = DischargeMilli::new(take_u64(section, &mut local));
                let feeds_raw = take_u16(section, &mut local);
                let course = take_km_course(path, section, &mut local)?;
                out.rivers.push(ContinentRiver {
                    id,
                    catchment_km2,
                    discharge,
                    feeds: (feeds_raw != 0).then_some(feeds_raw),
                    course,
                });
            }
        }
        at = end;
    }
    Ok(out)
}
