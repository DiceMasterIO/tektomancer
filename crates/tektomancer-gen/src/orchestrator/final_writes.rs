//! Final layer writes under one admitted receipt: global hydrology tables,
//! per-area files and the continent layer.

use super::*;
use std::collections::BTreeMap;
use tektomancer_core::formats::hydrology::{BasinNodeRow, FixedRecord, TABLE_HEADER_BYTES};
use tektomancer_core::hydrology::{
    AnnualCatchment, BasinId, GlobalLake, GlobalReach, HydrologyMetadata, SharedCrossing,
};
use tektomancer_core::water::{AreaWater, LakeOrigin};
use tektomancer_core::{
    encode_cells, encode_continent_objects, encode_objects, encode_overview, AreaCells, AreaCoord,
    AreaObjects, ContinentCell, ContinentObjects, ContinentOverview, ContinentRiver,
    DischargeMilli, HeightMm, RainfallMm, TempCentiC, TerrainPoint,
};

// This receipt only covers final layer writes and the repeated private child read.
// Mutable backend I/O remains charged by the already-admitted backend owners.
pub(super) struct FinalWrites {
    pub(super) bytes: u128,
    pub(super) operations: u128,
    pub(super) byte_limit: u128,
    pub(super) operation_limit: u128,
}
/// A total inside its admitted limit; an unrepresentable one is refused as the
/// largest requirement.
fn within(resource: &'static str, required: Option<u128>, limit: u128) -> Result<u128, GenError> {
    required
        .filter(|&n| n <= limit)
        .ok_or(GenError::ResourceEnvelope {
            resource,
            required: required.unwrap_or(u128::MAX),
            limit,
        })
}
impl FinalWrites {
    pub(super) fn charge(&mut self, bytes: u128, operations: u128) -> Result<(), GenError> {
        let bytes = self.bytes.checked_add(bytes);
        let bytes = within("requested bytes", bytes, self.byte_limit)?;
        let operations = self.operations.checked_add(operations);
        self.operations = within("file operations", operations, self.operation_limit)?;
        self.bytes = bytes;
        Ok(())
    }
    pub(super) fn global(
        &mut self,
        shared: &shared_solve::SharedArtifacts,
        index: &final_index::FinalIndex,
    ) -> Result<(), GenError> {
        let children: u128 = shared.nodes.iter().map(|n| n.children.len() as u128).sum();
        // One requested payload operation per record, one extra read per child,
        // and64 fixed header/create/flush/open/metadata operations. Buffered calls
        // may coalesce these; no cache-hit or syscall-count assumption is made.
        // Counts of rows held in memory cannot overflow these u128 totals.
        let mut bytes = children * BasinId::WIDTH as u128;
        let mut operations = children + 64;
        for (count, width) in [
            (shared.nodes.len() as u128, BasinNodeRow::WIDTH),
            (children, BasinId::WIDTH),
            (shared.lakes.len() as u128, GlobalLake::WIDTH),
            (index.reaches.len() as u128, GlobalReach::WIDTH),
            (index.crossings.len() as u128, SharedCrossing::WIDTH),
            (index.catchments.len() as u128, AnnualCatchment::WIDTH),
            (1, HydrologyMetadata::WIDTH),
        ] {
            bytes += count * width as u128 + u128::from(TABLE_HEADER_BYTES);
            operations += count;
        }
        self.charge(bytes, operations)
    }
}
pub(super) fn write_file(
    output: &WorldOutput,
    relative: &Path,
    bytes: &[u8],
    writes: &mut FinalWrites,
) -> Result<(), GenError> {
    // create_dir_all, create_new open, write_all and flush: attempted API calls.
    writes.charge(bytes.len() as u128, 4)?;
    output
        .write_layer(relative, bytes)
        .map_err(publication_error)
}
pub(super) fn create_private(path: &Path) -> Result<(), GenError> {
    std::fs::create_dir(path).map_err(|source| write_error(path, source))
}

/// Writes already composed cells and objects.
pub(super) fn write_area(
    area: AreaCoord,
    cells: &AreaCells,
    objects: &AreaObjects,
    output: &WorldOutput,
    writes: &mut FinalWrites,
) -> Result<(), GenError> {
    let dir = Path::new("areas").join(area.dir_name());
    write_file(output, &dir.join("cells.bin"), &encode_cells(cells), writes)?;
    write_file(
        output,
        &dir.join("objects.bin"),
        &encode_objects(objects)?,
        writes,
    )
}

/// The river and lake forms of a formed terrain (logic/02 §world-water
/// publication). They are written after every area, once the lake origins
/// found in any area are known.
pub(super) struct AreaForms<'a> {
    features: &'a WaterFeatures,
    recipe: u16,
    fine: Option<TerrainFileReader<File>>,
    origins: BTreeMap<BasinId, LakeOrigin>,
    areas: Vec<(AreaCoord, Vec<BasinId>, AreaWater)>,
}
impl<'a> AreaForms<'a> {
    pub(super) fn open(
        features: &'a WaterFeatures,
        recipe: u16,
        out: &Path,
    ) -> Result<Self, GenError> {
        // Recipe 9 also stores where the formed channel runs in each river cell
        // (review 3.2-14), read from the copied fine terrain.
        let fine = if recipe >= 9 {
            let path = out.join(tektomancer_core::formats::manifest::FINE_TERRAIN_PATH);
            Some(fine_input::open(&path)?)
        } else {
            None
        };
        Ok(Self {
            features,
            recipe,
            fine,
            origins: BTreeMap::new(),
            areas: Vec::new(),
        })
    }
    pub(super) fn add(
        &mut self,
        area: AreaCoord,
        cells: &AreaCells,
        objects: &AreaObjects,
        lakes: &[GlobalLake],
    ) {
        let origins = &mut self.origins;
        let mut water =
            water_forms::area_water(area, cells, objects, self.features, lakes, origins);
        if let Some(reader) = &mut self.fine {
            let mut node = |x_um: i64, y_um: i64| {
                let height = reader.sample(TerrainPoint { x_um, y_um }).ok().flatten();
                height.map(HeightMm::raw)
            };
            water.thalwegs = water_forms::thalwegs(area, objects, &mut node);
        }
        let ids = objects.lakes.iter().map(|l| l.global_id).collect();
        self.areas.push((area, ids, water));
    }
    pub(super) fn write(
        self,
        output: &WorldOutput,
        writes: &mut FinalWrites,
    ) -> Result<(), GenError> {
        for (area, ids, mut water) in self.areas {
            water_forms::resolve_origins(&mut water, &ids, &self.origins);
            // Recipe 7 adds saline flags and playas (layout version 2); recipe 6
            // keeps writing version 1 byte for byte.
            let bytes = match self.recipe {
                9.. => tektomancer_core::encode_water_v3(&water),
                7 | 8 => tektomancer_core::encode_water_v2(&water),
                _ => tektomancer_core::encode_water(&water),
            };
            let path = Path::new("areas").join(area.dir_name()).join("water.bin");
            write_file(output, &path, &bytes, writes)?;
        }
        Ok(())
    }
}

/// Writes the 1 km layer (feature 02) from the accepted continent, whose
/// rivers were extracted for its step-9 gate.
pub(super) fn write_continent(
    continent: &Continent,
    rivers: Vec<ContinentRiver>,
    output: &WorldOutput,
    writes: &mut FinalWrites,
) -> Result<(), GenError> {
    let (grid, climate, hydrology) = (&continent.grid, &continent.climate, &continent.hydrology);
    let (width, height) = (grid.width(), grid.height());
    let mut cells = Vec::with_capacity(usize::try_from(width * height).unwrap_or(0));
    for y in 0..height {
        for x in 0..width {
            let i = usize::try_from(y * width + x).unwrap_or(0);
            let downstream = hydrology.downstream_dir[i];
            cells.push(ContinentCell {
                height: grid.get(x, y),
                temperature: TempCentiC::new(climate.temperature[i]),
                rainfall: RainfallMm::new(climate.rainfall[i]),
                regime: climate.regime[i],
                downstream: (downstream != tektomancer_core::NO_DOWNSTREAM).then_some(downstream),
                catchment_km2: hydrology.catchment_km2[i],
                discharge: DischargeMilli::new(hydrology.discharge_l_s[i]),
            });
        }
    }
    let overview = ContinentOverview {
        width,
        height,
        cells,
    };
    let dir = Path::new("continent");
    write_file(
        output,
        &dir.join("overview.bin"),
        &encode_overview(&overview),
        writes,
    )?;
    write_file(
        output,
        &dir.join("objects.bin"),
        &encode_continent_objects(&ContinentObjects { rivers }),
        writes,
    )
}
