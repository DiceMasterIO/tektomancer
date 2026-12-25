//! The accepted-edge run codec: a fixed header and checksummed 32-byte rows,
//! shared by the intermediate runs and the retained final file.
use super::Budget;
use crate::hydrology::{
    external_sort::RunFormat,
    routing::Extent,
    saddles::{edge_key, Saddle},
    scratch::checksum,
};

pub(super) fn encode(e: Saddle) -> [u8; 32] {
    let mut b = [0; 32];
    b[..24].copy_from_slice(&e.encode());
    let c = checksum(&b[..24]);
    b[24..].copy_from_slice(&c.to_le_bytes());
    b
}
pub(super) fn decode(b: &[u8], extent: Extent) -> Result<Saddle, &'static str> {
    let row: &[u8; 32] = b.try_into().map_err(|_| "row width")?;
    let (payload, sum) = row.split_first_chunk::<24>().ok_or("payload width")?;
    if checksum(payload).to_le_bytes() != *sum {
        return Err("checksum");
    }
    Saddle::decode(*payload, extent).ok_or("saddle")
}
/// Edges are encoded, checked and ordered within their extent.
impl RunFormat for Extent {
    type Budget = Budget;
    type Row = Saddle;
    type Key = (i32, u64, u64, u64, u64);
    type Bytes = [u8; 32];
    type Header = [u8; 32];
    const WIDTH: usize = 32;
    const STEM: &'static str = "accepted-run";
    const WRONG_LENGTH: &'static str = "file length";
    const WRONG_ORDER: &'static str = "run order";
    fn header(self, rows: u64) -> [u8; 32] {
        let mut b = [0; 32];
        b[..8].copy_from_slice(b"ARDAMST1");
        b[8..12].copy_from_slice(&self.width().to_le_bytes());
        b[12..16].copy_from_slice(&self.height().to_le_bytes());
        b[16..24].copy_from_slice(&rows.to_le_bytes());
        b[24..28].copy_from_slice(&32u32.to_le_bytes());
        b
    }
    fn encode(self, row: Saddle) -> [u8; 32] {
        encode(row)
    }
    fn decode(self, bytes: &[u8]) -> Result<Saddle, &'static str> {
        decode(bytes, self)
    }
    fn key(self, row: Saddle) -> Self::Key {
        edge_key(self, row)
    }
}
