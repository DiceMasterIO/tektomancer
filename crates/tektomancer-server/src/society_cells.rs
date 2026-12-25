//! The world's `society/` rasters as cell-contract fields (adapter A11,
//! logic/16 §api-cell-society): `road` from `roads.bin`, `built_by` and
//! `land_use` from `landuse.bin`, `realm_id` from `realms.bin`.

use crate::error::{ServerError, ServerResult};
use std::path::Path;
use tektomancer_settle::{output, SettleError};

/// The society values of one cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SocietyCell {
    /// `tektomancer_ids::LandUse` code.
    pub land_use: u8,
    /// Owning settlement id, 0 for none.
    pub owner: u32,
    /// Realm id, 0 for none.
    pub realm: u16,
    /// `tektomancer_ids::RoadClass` code; `None` when the world's society has no
    /// `roads.bin` (written before it existed), so the stored cell road stands.
    pub road: Option<u8>,
}

/// The decoded society rasters, one value per global cell, row-major.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocietyCells {
    width: usize,
    height: usize,
    land_use: Vec<u8>,
    owner: Vec<u32>,
    realm: Vec<u16>,
    road: Option<Vec<u8>>,
}

/// The values of a raster read as `(width, height, values)`, which must
/// cover the world's `want` cells.
fn raster<T>(
    what: &str,
    read: Result<(usize, usize, T), SettleError>,
    want: (usize, usize),
) -> ServerResult<T> {
    let (w, h, values) = read.map_err(|e| ServerError::Internal(format!("society {what}: {e}")))?;
    if (w, h) == want {
        Ok(values)
    } else {
        Err(ServerError::Internal(format!(
            "society {what} is {w} × {h} cells, the world {} × {}",
            want.0, want.1
        )))
    }
}

impl SocietyCells {
    /// Reads `<society>/landuse.bin`, `realms.bin` and, when present,
    /// `roads.bin`; `Ok(None)` when the world has no `landuse.bin`.
    ///
    /// # Errors
    /// [`ServerError::Internal`] when a raster is unreadable or its size is
    /// not the world's `cells_wide × cells_high` (a stale `society/`).
    pub fn open(society: &Path, cells_wide: u32, cells_high: u32) -> ServerResult<Option<Self>> {
        let landuse = society.join("landuse.bin");
        if !landuse.exists() {
            return Ok(None);
        }
        let want = (cells_wide as usize, cells_high as usize);
        let uses = output::read_landuse(&landuse).map(|(w, h, u, o)| (w, h, (u, o)));
        let (land_use, owner) = raster("landuse.bin", uses, want)?;
        let realms = output::read_realm_map(&society.join("realms.bin"));
        let realm = raster("realms.bin", realms, want)?;
        let roads = society.join("roads.bin");
        let road = if roads.exists() {
            Some(raster("roads.bin", output::read_road_map(&roads), want)?)
        } else {
            None
        };
        Ok(Some(Self {
            width: want.0,
            height: want.1,
            land_use,
            owner,
            realm,
            road,
        }))
    }

    /// The values of global cell `(gx, gy)`; default (none) outside.
    #[must_use]
    pub fn at(&self, gx: u32, gy: u32) -> SocietyCell {
        let (x, y) = (gx as usize, gy as usize);
        if x >= self.width || y >= self.height {
            return SocietyCell::default();
        }
        let i = y * self.width + x;
        SocietyCell {
            land_use: self.land_use.get(i).copied().unwrap_or(0),
            owner: self.owner.get(i).copied().unwrap_or(0),
            realm: self.realm.get(i).copied().unwrap_or(0),
            road: self.road.as_ref().map(|r| r.get(i).copied().unwrap_or(0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::temp::Temp;

    /// Rasters of 4 x 3 cells that count up, without a road map at first.
    #[test]
    fn rasters_are_read_by_cell() {
        let dir = Temp::new();
        let open = |w, h| SocietyCells::open(&dir, w, h);
        assert_eq!(open(4, 3).unwrap(), None, "a world never settled");
        let codes: Vec<u8> = (0..12).map(|i| i % 11).collect();
        let owners: Vec<u32> = (0..12).collect();
        let realms: Vec<u16> = (0..12).map(|i| i % 5).collect();
        output::write_landuse(&dir.join("landuse.bin"), 4, 3, &codes, &owners).unwrap();
        output::write_realm_map(&dir.join("realms.bin"), 4, 3, &realms).unwrap();
        let cell = |road| SocietyCell {
            land_use: 9,
            owner: 9,
            realm: 4,
            road,
        };
        assert_eq!(open(4, 3).unwrap().unwrap().at(1, 2), cell(None));
        let roads: Vec<u8> = (0..12).map(|i| i % 4).collect();
        output::write_road_map(&dir.join("roads.bin"), 4, 3, &roads).unwrap();
        let cells = open(4, 3).unwrap().unwrap();
        assert_eq!(cells.at(1, 2), cell(Some(1)));
        assert_eq!(
            [cells.at(4, 0), cells.at(0, 3)],
            [SocietyCell::default(); 2]
        );
        // The society of another world.
        for (w, h) in [(3, 3), (4, 4)] {
            let refused = open(w, h).unwrap_err().to_string();
            assert!(refused.contains("landuse.bin is 4 × 3 cells"), "{refused}");
        }
    }
}
