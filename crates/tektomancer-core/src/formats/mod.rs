//! The only byte codec in the workspace (`01-architecture.md`).
//!
//! Layouts are hand-specified little-endian; each layer documents its own
//! row format. No other crate encodes or decodes world bytes.
//!
//! The file signatures (`ARDA…`) and the manifest's `arda_version` keep the
//! name the project had until 1.2.0: every stored world carries them.

pub mod area_objects_v4;
pub mod cells;
pub mod hydrology;
pub mod manifest;
pub mod objects;
pub mod overview;
pub mod shore;
pub mod terrain;
pub mod water;

use crate::error::FormatError;

/// The world-format major. Bumped only by a breaking layout change; loaders
/// refuse any other major with the regenerate remedy (`logic/05`).
/// 4: shared hydrology plus widened area records and discharge.
pub const FORMAT_VERSION: u32 = 4;

/// The writer and the cursor reader of each stored number type.
macro_rules! little_endian {
    ($($put:ident, $take:ident: $ty:ty;)+) => {$(
        /// Appends a little-endian number to `out`.
        pub(crate) fn $put(out: &mut Vec<u8>, v: $ty) {
            out.extend_from_slice(&v.to_le_bytes());
        }

        /// Reads the little-endian number at `at`, advancing the cursor. The
        /// caller has checked that its bytes are there.
        pub(crate) fn $take(src: &[u8], at: &mut usize) -> $ty {
            let mut bytes = [0; size_of::<$ty>()];
            bytes.copy_from_slice(&src[*at..*at + size_of::<$ty>()]);
            *at += size_of::<$ty>();
            <$ty>::from_le_bytes(bytes)
        }
    )+};
}
little_endian! {
    put_u16, take_u16: u16;
    put_u32, take_u32: u32;
    put_u64, take_u64: u64;
    put_i16, take_i16: i16;
    put_i32, take_i32: i32;
    put_i64, take_i64: i64;
}

/// Reads one byte at `at`, advancing the cursor.
pub(crate) fn take_u8(src: &[u8], at: &mut usize) -> u8 {
    let v = src[*at];
    *at += 1;
    v
}

/// Reads the stored enum byte `field` at `at`, advancing the cursor.
pub(crate) fn take_enum<T>(
    path: &str,
    field: &'static str,
    decode: impl Fn(u8) -> Option<T>,
    src: &[u8],
    at: &mut usize,
) -> Result<T, FormatError> {
    let raw = take_u8(src, at);
    decode(raw).ok_or_else(|| FormatError::unknown(path, field, raw))
}

/// Checks that `extra` bytes follow `at`. The sum saturates, so a crafted
/// length reads as past the end of the file instead of wrapping around the
/// check, and the error names the length the layout asked for.
pub(crate) fn need(path: &str, src: &[u8], at: usize, extra: usize) -> Result<(), FormatError> {
    let end = at.saturating_add(extra);
    if end <= src.len() {
        Ok(())
    } else {
        Err(FormatError::eof(path, src.len(), end))
    }
}

/// Implements `from_u8` for a stored enum from its own discriminants, the
/// ones the encoders write with `as u8`.
macro_rules! from_u8 {
    ($ty:ident: $($variant:ident),+) => {
        impl $ty {
            /// Decodes a stored discriminant.
            #[must_use]
            pub const fn from_u8(v: u8) -> Option<Self> {
                match v {
                    $(x if x == Self::$variant as u8 => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}
pub(crate) use from_u8;
