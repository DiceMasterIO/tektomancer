//! Canonical fine-terrain access in bounded per-area windows (contract §fine).
//!
//! A window holds the exact lattice samples covering one area's cell
//! footprints (cell `(gx, gy)` covers `[100·gx, 100·gx + 100)` m, vocabulary
//! I1) and one extra lattice step, so every query on it equals the file
//! reader's integer bilinear rule bit for bit.
//!
//! Queries take world micrometres and read the lattice through the I1 cell
//! frame ([`tektomancer_core::FINE_FRAME_OFFSET_UM`]): lattice node `(0, 0)` is
//! the centre of cell `(0, 0)`, so a cell's fine centre height is exactly
//! its stored height and the surface agrees with tektomancer-refine's blocks.

use crate::contract::FineHeights;
use crate::error::{ServerError, ServerResult};
use std::io::{Read, Seek};
use tektomancer_core::{
    AreaCoord, HeightMm, TerrainField, TerrainFileReader, TerrainPoint, AREA_CELLS, CELL_SIZE_M,
    FINE_FRAME_OFFSET_UM,
};

/// Transient reader budget: verification chunk plus two decoded rows.
pub const FINE_READER_BYTES: u64 = 1 << 20;
/// One area edge in micrometres (512 × 100 m).
pub const AREA_SPAN_UM: i64 = AREA_CELLS as i64 * CELL_UM;
/// One cell in micrometres.
pub const CELL_UM: i64 = CELL_SIZE_M as i64 * 1_000_000;
/// Half a cell: the offset of a cell's centre from its north-west corner.
pub const HALF_CELL_UM: i64 = CELL_UM / 2;
/// Largest window accepted, in samples (a full area is about 1,318²).
pub const MAX_WINDOW_SAMPLES: usize = 1_500 * 1_500;

fn index_range(area: i32, origin: i64, step: i64, count: u32) -> ServerResult<(u32, u32)> {
    let start = i64::from(area) * AREA_SPAN_UM - FINE_FRAME_OFFSET_UM;
    let lo = (start - step - origin).div_euclid(step).max(0);
    let end = start + AREA_SPAN_UM + step - origin;
    let hi = (end + step - 1).div_euclid(step).min(i64::from(count) - 1);
    if hi <= lo {
        return Err(ServerError::NotFound(
            "fine terrain does not cover this area".into(),
        ));
    }
    let as_u32 = |v: i64| u32::try_from(v).map_err(|_| ServerError::Internal("window".into()));
    Ok((as_u32(lo)?, as_u32(hi)?))
}

/// Reads the window of exact lattice samples around area `at`.
///
/// # Errors
/// Missing coverage, the window size limit, allocation refusal, or file I/O.
pub fn read_window<R: Read + Seek>(
    reader: &mut TerrainFileReader<R>,
    at: AreaCoord,
) -> ServerResult<TerrainField> {
    let step = i64::from(reader.spacing_um());
    let origin = reader.origin();
    let (x0, x1) = index_range(at.x, origin.x_um, step, reader.width())?;
    let (y0, y1) = index_range(at.y, origin.y_um, step, reader.height())?;
    let (cols, rows) = (x1 - x0 + 1, y1 - y0 + 1);
    let count = usize::try_from(u64::from(cols) * u64::from(rows))
        .map_err(|_| ServerError::ResourceLimit("fine window".into()))?;
    if count > MAX_WINDOW_SAMPLES {
        return Err(ServerError::ResourceLimit(format!(
            "fine window of {count} samples exceeds {MAX_WINDOW_SAMPLES}"
        )));
    }
    let mut heights = Vec::new();
    heights
        .try_reserve_exact(count)
        .map_err(|_| ServerError::ResourceLimit("fine window allocation".into()))?;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let point = TerrainPoint {
                x_um: origin.x_um + i64::from(x) * step,
                y_um: origin.y_um + i64::from(y) * step,
            };
            let h = reader
                .sample(point)?
                .ok_or_else(|| ServerError::Internal("lattice point outside coverage".into()))?;
            heights.push(h);
        }
    }
    let window_origin = TerrainPoint {
        x_um: origin.x_um + i64::from(x0) * step,
        y_um: origin.y_um + i64::from(y0) * step,
    };
    TerrainField::new(window_origin, reader.spacing_um(), cols, rows, heights)
        .map_err(|e| ServerError::Internal(format!("fine window: {e}")))
}

fn bounds(field: &TerrainField) -> (TerrainPoint, TerrainPoint) {
    let step = i64::from(field.spacing_um());
    let o = field.origin();
    (
        o,
        TerrainPoint {
            x_um: o.x_um + i64::from(field.width() - 1) * step,
            y_um: o.y_um + i64::from(field.height() - 1) * step,
        },
    )
}

/// Where the piecewise-bilinear surface can take its extremes along one axis:
/// the clipped footprint ends plus every lattice line strictly inside.
fn candidates(lo: i64, hi: i64, origin: i64, step: i64) -> Vec<i64> {
    let mut out = vec![lo];
    let mut line = (lo - origin).div_euclid(step) * step + origin + step;
    while line < hi {
        out.push(line);
        line += step;
    }
    if hi != lo {
        out.push(hi);
    }
    out
}

/// Fine heights of cell `(gx, gy)`: the bilinear height at its centre
/// `(100·gx + 50, 100·gy + 50)` m and the exact extremes of the bilinear
/// surface over its footprint `[100·gx, 100·gx + 100]` m, clipped to terrain
/// coverage. In the I1 frame fine coverage runs from the first cell's
/// centre to the last cell's centre, so the outer half cells are clipped.
///
/// `None` when the footprint lies outside the window.
#[must_use]
pub fn footprint(field: &TerrainField, gx: u32, gy: u32) -> Option<FineHeights> {
    let (min, max) = bounds(field);
    let (x0, y0) = (
        i64::from(gx) * CELL_UM - FINE_FRAME_OFFSET_UM,
        i64::from(gy) * CELL_UM - FINE_FRAME_OFFSET_UM,
    );
    if x0 > max.x_um || y0 > max.y_um || x0 + CELL_UM < min.x_um || y0 + CELL_UM < min.y_um {
        return None;
    }
    // `point_clamped` takes world coordinates: the world centre of the cell.
    let centre = point_clamped(
        field,
        i64::from(gx) * CELL_UM + HALF_CELL_UM,
        i64::from(gy) * CELL_UM + HALF_CELL_UM,
    );
    let step = i64::from(field.spacing_um());
    let xs = candidates(
        x0.max(min.x_um),
        (x0 + CELL_UM).min(max.x_um),
        min.x_um,
        step,
    );
    let ys = candidates(
        y0.max(min.y_um),
        (y0 + CELL_UM).min(max.y_um),
        min.y_um,
        step,
    );
    let (mut lo, mut hi) = (centre.raw(), centre.raw());
    for &y_um in &ys {
        for &x_um in &xs {
            let h = field.sample(TerrainPoint { x_um, y_um })?.raw();
            lo = lo.min(h);
            hi = hi.max(h);
        }
    }
    let m = |h: i32| crate::contract::convert::mm_to_m(i64::from(h));
    Some(FineHeights {
        centre_m: m(centre.raw()),
        min_m: m(lo),
        max_m: m(hi),
    })
}

/// Bilinear fine height at a world point clamped to the window, so a point
/// in the outer half cells of the world, which the lattice does not cover,
/// still reads the nearest covered surface.
#[must_use]
pub fn point_clamped(field: &TerrainField, x_um: i64, y_um: i64) -> HeightMm {
    let (min, max) = bounds(field);
    let p = TerrainPoint { x_um, y_um }.fine_of_world();
    let p = TerrainPoint {
        x_um: p.x_um.clamp(min.x_um, max.x_um),
        y_um: p.y_um.clamp(min.y_um, max.y_um),
    };
    field.sample(p).unwrap_or(HeightMm::SEA_LEVEL)
}

/// Heap bytes held by a window.
#[must_use]
pub fn window_bytes(field: &TerrainField) -> usize {
    std::mem::size_of_val(field.heights())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use tektomancer_core::TerrainFileWriter;

    /// A window of 40 x 40 nodes 39.0625 m apart on a plane that rises 1 m a
    /// metre eastward, but for node (3, 3), which stands 100 m above it.
    fn window() -> TerrainField {
        let (step, file) = (39_062_500, Cursor::new(Vec::new()));
        let origin = TerrainPoint { x_um: 0, y_um: 0 };
        let mut writer = TerrainFileWriter::new(file, origin, step, 40, 40).unwrap();
        for y in 0..40 {
            let height = |x: i32| {
                let bump = if (x, y) == (3, 3) { 100_000 } else { 0 };
                HeightMm::new(x * 78_125 / 2 + bump)
            };
            writer
                .write_row(&(0..40).map(height).collect::<Vec<_>>())
                .unwrap();
        }
        let file = writer.finish().unwrap();
        let mut reader = TerrainFileReader::open(file, FINE_READER_BYTES).unwrap();
        let away = read_window(&mut reader, AreaCoord::new(1, 0));
        assert!(matches!(away, Err(ServerError::NotFound(_))));
        read_window(&mut reader, AreaCoord::new(0, 0)).unwrap()
    }

    /// Cell `n` covers lattice `100 n - 50` to `100 n + 50` metres (I1), so
    /// the lattice holds half of cell 0, and cell 15's centre but not all of
    /// it. The peak lies in cell (1, 1), off its centre.
    #[test]
    fn a_footprint_spans_the_heights_of_its_cell() {
        let field = window();
        for (gx, gy, centre, min, max) in [
            (0, 0, 0.0, 0.0, 50.0),
            (2, 1, 200.0, 150.0, 250.0),
            (1, 1, 131.36, 50.0, 217.187),
            (15, 0, 1500.0, 1450.0, 1523.437),
        ] {
            let f = footprint(&field, gx, gy).unwrap();
            let rounded = [f.centre_m, f.min_m, f.max_m].map(|m| (m * 1000.0).round() / 1000.0);
            assert_eq!(rounded, [centre, min, max], "{gx},{gy}");
        }
        assert!(footprint(&field, 16, 0).is_none() && footprint(&field, 0, 16).is_none());
    }

    #[test]
    fn a_point_past_the_lattice_reads_its_edge() {
        let field = window();
        let height = |x_m: i64| point_clamped(&field, x_m * 1_000_000, 50_000_000).raw();
        let read = [0, 50, 70, 1_573, 9_999].map(height);
        assert_eq!(read, [0, 0, 20_000, 1_523_000, 1_523_437]);
    }
}
