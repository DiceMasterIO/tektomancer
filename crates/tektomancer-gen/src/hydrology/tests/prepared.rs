//! The modeled domain and its private prepared tiles (logic/02 steps 1 and 2).
use super::*;
use crate::hydrology::prepared_codec::{decode_prepared, encode_prepared, PreparedFormatError};
use crate::hydrology::prepared_domain::PreparedDomain;
use crate::hydrology::types::{MarineBoundary, PreparedExtent, PreparedTerrain};
use tektomancer_core::{AreaCoord, CellCoord, GenerateConfig, LatitudeBand, SizeKm};

/// The modeled domain of a request in kilometres.
pub(super) fn domain(width: u32, height: u32) -> PreparedDomain {
    let (size, band) = (SizeKm::new(width, height), LatitudeBand::new(35, 55));
    PreparedDomain::for_config(GenerateConfig::new(size, band, 15).unwrap()).unwrap()
}

/// Each axis is the larger of the requested kilometres and the exported areas;
/// tiles beyond the last whole area are modeled but not exported.
#[test]
fn a_domain_holds_request_and_exported_areas() {
    let micro = PreparedDomain::for_config(GenerateConfig::MICRO).unwrap();
    for (d, cells, tiles, exported) in [
        (micro, [1_024, 2_048], [2, 4, 8], 8),
        (domain(500, 1_000), [5_000, 10_000], [10, 20, 200], 171),
        (domain(4_000, 4_000), [40_000; 2], [79, 79, 6_241], 6_084),
    ] {
        assert_eq!([d.width(), d.height()], cells);
        assert_eq!([d.columns(), d.rows(), d.count()], tiles);
        assert_eq!(d.entries().filter(|e| e.exported).count(), exported);
    }
    let d = domain(500, 1_000);
    for (x, y) in [(-1, 0), (0, -1), (10, 0), (0, 20), (i32::MAX, i32::MAX)] {
        assert_eq!(d.ordinal(AreaCoord::new(x, y)), None);
    }
    assert_eq!(d.entry(200), None);
    let saved = d.hydrology();
    assert_eq!([saved.width_cells, saved.height_cells], [5_000, 10_000]);
    let areas = [saved.exported_areas_wide, saved.exported_areas_high];
    assert_eq!(areas, [9, 19]);
    let words = [5_000_u32, 10_000, 9, 19, 200, 0].map(u32::to_le_bytes);
    assert_eq!(d.encode()[..], [b"ARDAPDI1", words.as_flattened()].concat());
}

#[test]
fn tiles_cover_every_supported_domain_once() {
    for km in 64..=4_000 {
        let (d, mut cells) = (domain(km, 64), 0);
        for (i, e) in (0..).zip(d.entries()) {
            assert_eq!(d.ordinal(e.area), Some(i));
            let (x, y, b) = (e.area.x as u32, e.area.y as u32, e.valid.boundary);
            let size = [e.valid.width, e.valid.height].map(u32::from);
            assert_eq!([b.west, b.north], [x == 0, y == 0]);
            let end = [x * 512 + size[0], y * 512 + size[1]];
            assert_eq!(
                [b.east, b.south],
                [end[0] == d.width(), end[1] == d.height()]
            );
            assert_eq!(e.exported, size == [512, 512]);
            cells += size[0] * size[1];
        }
        assert_eq!(cells, d.width() * d.height(), "{km} km");
    }
    // A request that never went through its constructor is checked again.
    let mut config = serde_json::to_value(GenerateConfig::MICRO).unwrap();
    config["size_km"]["width"] = 63.into();
    let config = serde_json::from_value(config).unwrap();
    assert!(PreparedDomain::for_config(config).is_err());
}

/// The first tile of a world of so many cells.
pub(super) fn terrain(width: u16, height: u16) -> PreparedTerrain {
    let mut boundary = MarineBoundary::default();
    (boundary.north, boundary.west) = (true, true);
    (boundary.east, boundary.south) = (width < 512, height < 512);
    let wide = |i: i32| i * 8_000 - 1_000_000_000;
    PreparedTerrain {
        area: AreaCoord::new(0, 0),
        valid: PreparedExtent {
            width,
            height,
            boundary,
        },
        heights: (0..512 * 512).map(|i| HeightMm::new(wide(i))).collect(),
        annual_rain: vec![RainfallMm::new(u16::MAX); 512 * 512],
        temperature_base_centi: (0..512 * 512).map(|i| -wide(i)).collect(),
    }
}

/// Only the modeled rows and columns of a tile are stored.
#[test]
fn a_prepared_tile_is_cropped_and_sealed() {
    let input = terrain(2, 3);
    let bytes = encode_prepared(&input).unwrap();
    let header = [2, 0, 3, 0, 15, 0, 0, 0, 10, 0, 0, 0, 6, 0, 0, 0];
    assert_eq!(bytes[..32], [&b"ARDAPRP1"[..], &[0; 8], &header].concat());
    let decode = |bytes: &mut Vec<u8>| decode_prepared(input.area, input.valid, bytes);
    let tile = decode(&mut bytes.clone()).unwrap();
    assert_eq!((tile.area(), tile.valid()), (input.area, input.valid));
    assert_eq!((bytes.len(), tile.cells().len()), (32 + 6 * 10, 6));
    for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 2)] {
        let at = CellCoord::new(x, y).unwrap();
        let (cell, i) = (tile.get(at).unwrap(), at.index());
        assert_eq!(cell.height, input.heights[i]);
        assert_eq!(cell.annual_rain.raw(), u16::MAX);
        assert_eq!(cell.temperature_base_centi, input.temperature_base_centi[i]);
    }
    for (x, y) in [(2, 0), (0, 3)] {
        assert_eq!(tile.get(CellCoord::new(x, y).unwrap()), None);
    }
    for i in 0..32 {
        let mut bad = bytes.clone();
        bad[i] ^= 1;
        assert_eq!(decode(&mut bad), Err(PreparedFormatError::Header));
    }
    let changes = changes! { b: Vec<u8> =>
        "byte count disagrees with its indexed extent": b.push(0), b.pop(), b.truncate(20), b.clear();
    };
    refuses(&bytes, decode, changes);
}

#[test]
fn tiles_must_lie_inside_the_largest_world() {
    let encode = |t: &mut PreparedTerrain| {
        (t.valid.boundary.north, t.valid.boundary.west) = (t.area.y == 0, t.area.x == 0);
        encode_prepared(t)
    };
    let changes = changes! { t: PreparedTerrain =>
        "invalid prepared tile extent or coordinate": t.valid.width = 0, t.valid.height = 0,
            t.valid.width = 513, t.valid.height = 513, t.area.x = -1, t.area.y = -1,
            t.area.x = i32::MAX, (t.area.x, t.valid.width) = (78, 65),
            (t.area.y, t.valid.height) = (78, 65);
        "": (t.area.x, t.valid.width) = (78, 64), (t.area.y, t.valid.height) = (78, 64),
            (t.valid.width, t.valid.height) = (512, 512);
        "must contain exactly 512 by 512 cells": t.heights.pop(), t.annual_rain.pop(),
            t.temperature_base_centi.pop();
    };
    refuses(&terrain(2, 3), encode, changes);
    // The sides of the domain follow from the coordinate.
    let changes = changes! { t: PreparedTerrain =>
        "invalid prepared tile extent or coordinate": t.valid.boundary.north = false,
            t.valid.boundary.west = false;
    };
    refuses(&terrain(2, 3), |t| encode_prepared(t), changes);
}
