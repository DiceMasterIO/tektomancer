//! Registered samples of one persisted physical terrain for downstream stages.
//!
//! The 1 km and 100 m lattices share origin (0,0): every climate/drainage node
//! is the exact same query as the corresponding hundred-metre node. No extra
//! relief, clamping, erosion or datum shift is applied during this handoff.
use super::{write_error, GenError};
use crate::continent::{ContinentGrid, ContinentGridError};
use crate::hydrology::prepared_domain::{DomainError, PreparedDomain};
use std::{
    fs::File,
    io::{Read, Seek},
    path::Path,
};
use tektomancer_core::{GenerateConfig, TerrainFileError, TerrainFileReader, TerrainPoint};

/// Row buffer of every reader of a canonical terrain file.
pub(super) const READER_BYTES: u64 = 1 << 20;

/// A fine terrain cannot supply a requested downstream raster.
#[derive(Debug, thiserror::Error)]
pub enum FineInputError {
    /// File validation or sampling failed.
    #[error(transparent)]
    File(#[from] TerrainFileError),
    /// Invalid modeled domain.
    #[error(transparent)]
    Domain(#[from] DomainError),
    /// Invalid continent shape.
    #[error(transparent)]
    Grid(#[from] ContinentGridError),
    /// Arithmetic or allocation is not representable.
    #[error("fine terrain input raster allocation failed")]
    Allocation,
    /// No edge extrapolation is allowed.
    #[error("fine terrain does not cover the requested or modeled domain")]
    Coverage,
    /// Output payload exceeds the caller's explicit remaining RAM allowance.
    #[error("fine terrain input needs {required} bytes, limit {limit}")]
    Budget {
        /// Required output raster payload.
        required: u64,
        /// Caller allowance, excluding an already-owned reader.
        limit: u64,
    },
}

/// Open a finalized canonical terrain file, checking its header and checksum.
///
/// # Errors
/// Reports a missing or unreadable file, or one that is not a valid terrain.
pub(super) fn open(path: &Path) -> Result<TerrainFileReader<File>, GenError> {
    let file = File::open(path).map_err(|source| write_error(path, source))?;
    Ok(TerrainFileReader::open(file, READER_BYTES).map_err(FineInputError::from)?)
}

/// Validate coverage of both the requested closed extent and prepared fringe.
///
/// # Errors
/// Rejects invalid configuration or incomplete coverage before allocating a raster.
pub fn validate_coverage<R: Read + Seek>(
    source: &TerrainFileReader<R>,
    config: GenerateConfig,
) -> Result<PreparedDomain, FineInputError> {
    let domain = PreparedDomain::for_config(config)?;
    let size = config.size_km();
    let required_x =
        (i64::from(size.width) * 1_000_000_000).max(i64::from(domain.width() - 1) * 100_000_000);
    let required_y =
        (i64::from(size.height) * 1_000_000_000).max(i64::from(domain.height() - 1) * 100_000_000);
    let origin = source.origin();
    let end_x =
        i128::from(origin.x_um) + i128::from(source.width() - 1) * i128::from(source.spacing_um());
    let end_y =
        i128::from(origin.y_um) + i128::from(source.height() - 1) * i128::from(source.spacing_um());
    if origin.x_um > 0
        || origin.y_um > 0
        || end_x < i128::from(required_x)
        || end_y < i128::from(required_y)
    {
        return Err(FineInputError::Coverage);
    }
    Ok(domain)
}

fn raster<R: Read + Seek>(
    source: &mut TerrainFileReader<R>,
    width: u32,
    height: u32,
    spacing_um: i64,
    max_output_bytes: u64,
) -> Result<Vec<i32>, FineInputError> {
    let count = u64::from(width) * u64::from(height);
    let required = count.checked_mul(4).ok_or(FineInputError::Allocation)?;
    if required > max_output_bytes {
        return Err(FineInputError::Budget {
            required,
            limit: max_output_bytes,
        });
    }
    let count = usize::try_from(count).map_err(|_| FineInputError::Allocation)?;
    let mut result = Vec::new();
    result
        .try_reserve_exact(count)
        .map_err(|_| FineInputError::Allocation)?;
    for y in 0..height {
        for x in 0..width {
            result.push(
                source
                    .sample(TerrainPoint {
                        x_um: i64::from(x) * spacing_um,
                        y_um: i64::from(y) * spacing_um,
                    })?
                    .ok_or(FineInputError::Coverage)?
                    .raw(),
            );
        }
    }
    Ok(result)
}

/// Sample the requested 1 km climate/drainage grid from persisted terrain.
///
/// `max_output_bytes` admits the returned grid only; the reader is already owned.
/// # Errors
/// Reports coverage, resource, allocation and file errors without a fallback surface.
pub fn continent<R: Read + Seek>(
    source: &mut TerrainFileReader<R>,
    config: GenerateConfig,
    max_output_bytes: u64,
) -> Result<ContinentGrid, FineInputError> {
    validate_coverage(source, config)?;
    let size = config.size_km();
    let heights = raster(
        source,
        size.width,
        size.height,
        1_000_000_000,
        max_output_bytes,
    )?;
    Ok(ContinentGrid::from_heights(
        i32::try_from(size.width).map_err(|_| FineInputError::Allocation)?,
        i32::try_from(size.height).map_err(|_| FineInputError::Allocation)?,
        heights,
    )?)
}

/// Sample the complete 100 m prepared bed, including unexported fringe cells.
///
/// No evolution is applied here. If a subsequent formation step changes these
/// heights, its output must become the authority before climate or routing.
/// # Errors
/// Reports coverage, resource, allocation and file errors without a fallback surface.
pub fn prepared_heights<R: Read + Seek>(
    source: &mut TerrainFileReader<R>,
    config: GenerateConfig,
    max_output_bytes: u64,
) -> Result<Vec<i32>, FineInputError> {
    let domain = validate_coverage(source, config)?;
    raster(
        source,
        domain.width(),
        domain.height(),
        100_000_000,
        max_output_bytes,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{orchestrator::tests::fixtures::terrain, temp::Temp};

    /// The 100 m cells of 102 × 204 km end at 102.3 and 204.7 km.
    #[test]
    fn a_terrain_must_cover_the_fringe() {
        let dir = Temp::new();
        let path = dir.join("nodes a km apart");
        for (origin, nodes, covers) in [
            ([0, 0], [104, 206], true),
            ([0, 0], [103, 206], false),
            ([0, 0], [104, 205], false),
            ([1, 0], [105, 206], false),
            ([0, 1], [104, 207], false),
        ] {
            terrain(&path, origin, 1_000_000_000, nodes, |_, _| 1);
            let checked = validate_coverage(&open(&path).unwrap(), GenerateConfig::MICRO);
            assert_eq!(checked.is_ok(), covers, "{origin:?} {nodes:?}");
        }
    }
}
