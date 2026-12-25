//! Stored fixed-point cell fields to contract units (see the field docs in [`super`]).

use super::{
    snow, CellSample, CoastSample, CoverDto, FineHeights, LakeMembership, LandUseDto,
    RiverMembership, RoadDto, TerrainKindDto, CELL_M, CONTRACT_VERSION,
};
use crate::society_cells::SocietyCell;
use tektomancer_core::{Cell, Cover, HeightMm, Lake, RiverSegment, RoadClass, TerrainKind};

/// One drainage cell is 100 m × 100 m = 0.01 km².
pub const KM2_PER_CELL: f64 = 0.01;

/// Millimetres to metres.
#[must_use]
pub fn mm_to_m(mm: i64) -> f64 {
    // Heights and depths stay well inside f64's exact-integer range.
    #[allow(clippy::cast_precision_loss)]
    let mm = mm as f64;
    mm / 1000.0
}

/// Height newtype to metres.
#[must_use]
pub fn height_m(h: HeightMm) -> f64 {
    mm_to_m(i64::from(h.raw()))
}

/// Terrain kind to its contract name.
#[must_use]
pub const fn terrain(kind: TerrainKind) -> TerrainKindDto {
    match kind {
        TerrainKind::Sea => TerrainKindDto::Sea,
        TerrainKind::Land => TerrainKindDto::Land,
        TerrainKind::Lake => TerrainKindDto::Lake,
    }
}

/// Cover to its contract name.
#[must_use]
pub const fn cover(cover: Cover) -> CoverDto {
    match cover {
        Cover::Bare => CoverDto::Bare,
        Cover::Grass => CoverDto::Grass,
        Cover::Scrub => CoverDto::Scrub,
        Cover::Forest => CoverDto::Forest,
        Cover::Marsh => CoverDto::Marsh,
        Cover::Rock => CoverDto::Rock,
        Cover::Ice => CoverDto::Ice,
    }
}

/// Road class to its contract name.
#[must_use]
pub const fn road(road: RoadClass) -> RoadDto {
    match road {
        RoadClass::None => RoadDto::None,
        RoadClass::Track => RoadDto::Track,
        RoadClass::Road => RoadDto::Road,
        RoadClass::Highway => RoadDto::Highway,
    }
}

/// A 0–255 index as a 0–1 fraction.
#[must_use]
pub fn unit(v: u8) -> f64 {
    f64::from(v) / 255.0
}

/// Discharge in L/s (thousandths of m³/s) to m³/s.
#[must_use]
pub fn discharge_m3s(raw: u64) -> f64 {
    // Annual discharge never approaches 2^53 L/s.
    #[allow(clippy::cast_precision_loss)]
    let raw = raw as f64;
    raw / 1000.0
}

/// Where a cell sits, in every coordinate frame the contract reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellPlace {
    /// Global column.
    pub gx: u32,
    /// Global row.
    pub gy: u32,
    /// Area column.
    pub ax: i32,
    /// Area row.
    pub ay: i32,
    /// Local column.
    pub cx: u16,
    /// Local row.
    pub cy: u16,
}

/// Saved river segment to the cell-level membership record.
#[must_use]
pub fn river(segment: &RiverSegment) -> RiverMembership {
    RiverMembership {
        segment_id: segment.id,
        global_reach_id: segment.global_id.0.to_string(),
        order: segment.order,
        width_m: f64::from(segment.width_dm) / 10.0,
        discharge_m3s: discharge_m3s(segment.discharge.raw()),
    }
}

/// Saved lake to the cell-level membership record at a cell of height `ground`.
#[must_use]
pub fn lake(lake: &Lake, ground: HeightMm) -> LakeMembership {
    let depth = (i64::from(lake.surface.raw()) - i64::from(ground.raw())).max(0);
    LakeMembership {
        lake_id: lake.id,
        global_basin_id: lake.global_id.0.to_string(),
        surface_m: height_m(lake.surface),
        depth_m: mm_to_m(depth),
        max_depth_m: mm_to_m(i64::from(lake.depth_mm)),
    }
}

/// Derived inputs that need neighbours, objects or the fine layer.
#[derive(Debug, Clone, Default)]
pub struct Derived {
    /// Coast facts.
    pub coast: Option<CoastSample>,
    /// River membership.
    pub river: Option<RiverMembership>,
    /// Lake membership.
    pub lake: Option<LakeMembership>,
    /// Fine heights.
    pub fine: Option<FineHeights>,
    /// The cell's `society/` raster values, when the world has them.
    pub society: Option<SocietyCell>,
    /// The snow line at the cell's latitude on a recipe-9 world
    /// (`tektomancer_core::biome`); `None` keeps the mid-latitude line.
    pub lines: Option<tektomancer_core::biome::Lines>,
}

/// A society raster road code (`tektomancer_ids::RoadClass::code`) to its contract
/// name; unknown codes read as no road.
#[must_use]
pub const fn society_road(code: u8) -> RoadDto {
    match tektomancer_ids::RoadClass::from_code(code) {
        Some(tektomancer_ids::RoadClass::Track) => RoadDto::Track,
        Some(tektomancer_ids::RoadClass::Road) => RoadDto::Road,
        Some(tektomancer_ids::RoadClass::Highway) => RoadDto::Highway,
        Some(tektomancer_ids::RoadClass::Footpath) => RoadDto::Footpath,
        Some(tektomancer_ids::RoadClass::None) | None => RoadDto::None,
    }
}

/// A `landuse.bin` code to its contract name; unknown codes read as none.
#[must_use]
pub const fn land_use(code: u8) -> LandUseDto {
    use tektomancer_ids::LandUse as L;
    match L::from_code(code) {
        Some(L::Built) => LandUseDto::Built,
        Some(L::Field) => LandUseDto::Field,
        Some(L::Pasture) => LandUseDto::Pasture,
        Some(L::Orchard) => LandUseDto::Orchard,
        Some(L::Woodland) => LandUseDto::Woodland,
        Some(L::Mill) => LandUseDto::Mill,
        Some(L::Mine) => LandUseDto::Mine,
        Some(L::Meadow) => LandUseDto::Meadow,
        Some(L::Fallow) => LandUseDto::Fallow,
        Some(L::Farmstead) => LandUseDto::Farmstead,
        Some(L::None) | None => LandUseDto::None,
    }
}

/// `road`, `built_by`, `land_use` and `realm_id` of a cell: from its society
/// rasters when present (logic/16 §api-cell-society), else the stored cell.
fn society_fields(
    cell: &Cell,
    society: Option<SocietyCell>,
) -> (RoadDto, Option<String>, Option<LandUseDto>, Option<String>) {
    let id = |v: u32| (v != 0).then(|| v.to_string());
    match society {
        Some(s) => (
            s.road.map_or_else(|| road(cell.road), society_road),
            id(s.owner),
            Some(land_use(s.land_use)),
            id(u32::from(s.realm)),
        ),
        None => (road(cell.road), id(u32::from(cell.built_by)), None, None),
    }
}

/// Assembles the contract sample for one stored cell.
#[must_use]
pub fn cell_sample(cell: &Cell, at: CellPlace, derived: Derived) -> CellSample {
    let height = height_m(cell.height);
    let temperature_c = f64::from(cell.temperature.raw()) / 100.0;
    let slope_deg = f64::from(cell.slope_milli_deg) / 1000.0;
    let snow = snow::snow_under(
        derived
            .lines
            .unwrap_or(tektomancer_core::biome::Lines::LEGACY),
        (cell.cover, cell.terrain),
        temperature_c,
        height,
        slope_deg,
        derived.fine.map(|f| f.max_m),
    );
    let (road, built_by, land_use, realm_id) = society_fields(cell, derived.society);
    CellSample {
        contract_version: CONTRACT_VERSION,
        gx: at.gx,
        gy: at.gy,
        ax: at.ax,
        ay: at.ay,
        cx: at.cx,
        cy: at.cy,
        x_m: f64::from(at.gx) * CELL_M,
        y_m: f64::from(at.gy) * CELL_M,
        centre_x_m: (f64::from(at.gx) + 0.5) * CELL_M,
        centre_y_m: (f64::from(at.gy) + 0.5) * CELL_M,
        height_m: height,
        terrain: terrain(cell.terrain),
        cover: cover(cell.cover),
        slope_deg,
        // The v1 contract's bearing is 0–359: recipe 9 stores north as 360
        // (`tektomancer_core::biome::aspect`), which reads 0 here, as flat does;
        // `slope_deg` tells them apart.
        aspect_deg: f64::from(
            tektomancer_core::biome::aspect::bearing(cell.aspect_deg).unwrap_or(0),
        ),
        temperature_c,
        rainfall_mm: f64::from(cell.rainfall.raw()),
        moisture: unit(cell.moisture),
        wetness: unit(cell.wetness),
        forest_density: unit(cell.forest_density),
        drainage_area_km2: f64::from(cell.drainage_area_cells) * KM2_PER_CELL,
        discharge_m3s: discharge_m3s(cell.discharge.raw()),
        watercourse_order: cell.watercourse_order,
        watercourse_width_m: f64::from(cell.watercourse_width_dm) / 10.0,
        height_above_river_m: f64::from(cell.height_above_river_dm) / 10.0,
        road,
        built_by,
        land_use,
        realm_id,
        coast: derived.coast.unwrap_or(CoastSample {
            is_coast: false,
            distance_m: None,
        }),
        snow,
        river: derived.river,
        lake: derived.lake,
        fine: derived.fine,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use tektomancer_core::{DischargeMilli, RainfallMm, TempCentiC};

    /// Cell 3,3 of area 1,0 with what is derived for it.
    pub(crate) fn sample(cell: &Cell, derived: Derived) -> CellSample {
        let at = CellPlace {
            gx: 515,
            gy: 3,
            ax: 1,
            ay: 0,
            cx: 3,
            cy: 3,
        };
        cell_sample(cell, at, derived)
    }

    /// Fields the fixture worlds leave empty, in the units of `CellSample`.
    #[test]
    fn stored_fields_convert_to_plain_units() {
        let cell = Cell {
            height: HeightMm::new(-2_000_500),
            terrain: TerrainKind::Land,
            cover: Cover::Ice,
            slope_milli_deg: 12_500,
            aspect_deg: 360,
            temperature: TempCentiC::new(-325),
            rainfall: RainfallMm::new(840),
            moisture: 255,
            forest_density: 51,
            wetness: 0,
            drainage_area_cells: 250,
            discharge: DischargeMilli::new(12_345),
            watercourse_order: 3,
            watercourse_width_dm: 45,
            height_above_river_dm: 123,
            road: RoadClass::Track,
            built_by: 7,
        };
        let mut sample = json!(sample(&cell, Derived::default()));
        sample.as_object_mut().unwrap().remove("snow");
        let expected = json!({
            "contract_version": 3, "gx": 515, "gy": 3, "ax": 1, "ay": 0, "cx": 3, "cy": 3,
            "x_m": 51_500.0, "y_m": 300.0, "centre_x_m": 51_550.0, "centre_y_m": 350.0,
            "height_m": -2000.5, "terrain": "land", "cover": "ice", "slope_deg": 12.5,
            // Recipe 9 stores north as 360.
            "aspect_deg": 0.0, "temperature_c": -3.25, "rainfall_mm": 840.0, "moisture": 1.0,
            "wetness": 0.0, "forest_density": 0.2, "drainage_area_km2": 2.5,
            "discharge_m3s": 12.345, "watercourse_order": 3, "watercourse_width_m": 4.5,
            "height_above_river_m": 12.3, "road": "track", "built_by": "7", "land_use": null,
            "realm_id": null, "coast": { "is_coast": false, "distance_m": null },
            "river": null, "lake": null, "fine": null,
        });
        assert_eq!(sample, expected);
    }

    /// logic/16 §api-cell-society: the society's rasters replace the stored
    /// road and owner, but for a road map older than `roads.bin`.
    #[test]
    fn society_rasters_replace_stored_fields() {
        let mut cell = Cell::default();
        (cell.road, cell.built_by) = (RoadClass::Highway, 7);
        let fields = |land_use, owner, realm, road| {
            let mut society = SocietyCell::default();
            (society.land_use, society.owner) = (land_use, owner);
            (society.realm, society.road) = (realm, road);
            json!(society_fields(&cell, Some(society)))
        };
        let fallow = json!(["footpath", "70000", "fallow", "2"]);
        assert_eq!(fields(9, 70_000, 2, Some(4)), fallow);
        let wild = json!(["none", null, "none", null]);
        assert_eq!(fields(0, 0, 0, Some(0)), wild);
        let unknown = json!(["highway", "1", "none", "1"]);
        assert_eq!(fields(200, 1, 1, None), unknown);
        for class in tektomancer_ids::LandUse::ALL {
            assert_eq!(json!(land_use(class.code())), json!(class));
        }
        for code in 0..5 {
            let class = tektomancer_ids::RoadClass::from_code(code);
            assert_eq!(json!(society_road(code)), json!(class));
        }
    }

    #[test]
    fn a_lake_is_never_below_dry_ground() {
        let record = Lake {
            global_id: tektomancer_core::BasinId(u64::MAX),
            id: 2,
            surface: HeightMm::new(10_000),
            depth_mm: 4_000,
            outlet: None,
            cells: Vec::new(),
        };
        let depth = |ground| lake(&record, HeightMm::new(ground)).depth_m;
        assert_eq!((depth(7_500), depth(12_000)), (2.5, 0.0));
    }
}
