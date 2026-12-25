//! Images of a synthetic world, and the rules every image keeps.

#[path = "../../../tests/support/golden.rs"]
pub(crate) mod golden;
mod images;
mod refusals;
mod rules;
pub(crate) mod scene;

use crate::channels::{AreaRaster, ChannelInput};
use crate::*;
use tektomancer_core::hydrology::*;
use tektomancer_core::{AreaCells, AreaObjects, Cell, CellCoord, DischargeMilli, GlobalCell};
use tektomancer_core::{HeightMm, Lake, TerrainKind};

const SIDES: [(AtlasNeighbor, i32, i32); 8] = [
    (AtlasNeighbor::North, 0, -1),
    (AtlasNeighbor::NorthEast, 1, -1),
    (AtlasNeighbor::East, 1, 0),
    (AtlasNeighbor::SouthEast, 1, 1),
    (AtlasNeighbor::South, 0, 1),
    (AtlasNeighbor::SouthWest, -1, 1),
    (AtlasNeighbor::West, -1, 0),
    (AtlasNeighbor::NorthWest, -1, -1),
];

fn at(x: u16, y: u16) -> CellCoord {
    CellCoord::new(x, y).unwrap()
}

const fn global(x: u32, y: u32) -> GlobalCell {
    GlobalCell { x, y }
}

fn cell(terrain: TerrainKind, height_mm: i32) -> Cell {
    river(terrain, height_mm, 0)
}

/// A cell with a river of this discharge.
fn river(terrain: TerrainKind, height_mm: i32, discharge: u64) -> Cell {
    let mut cell = Cell::default();
    (cell.terrain, cell.height) = (terrain, HeightMm::new(height_mm));
    cell.discharge = DischargeMilli::new(discharge);
    cell.watercourse_width_dm = channel_width_dm(cell.discharge).unwrap();
    cell
}

/// An area whose cell at x,y is `cell(x, y)`.
fn area(cell: impl Fn(u16, u16) -> Cell) -> AreaCells {
    let mut cells = AreaCells::flat(Cell::default());
    for (x, y) in (0..512).flat_map(|y| (0..512).map(move |x| (x, y))) {
        cells.set(at(x, y), cell(x, y));
    }
    cells
}

/// The Atlas shading of an area that is a world of its own.
fn alone(cells: &AreaCells, lakes: &[Lake]) -> AtlasTerrain {
    let mut halo = AtlasHalo::new();
    SIDES
        .iter()
        .for_each(|side| halo.mark_world_edge(side.0).unwrap());
    AtlasTerrain::new_with_lakes(cells, lakes, halo).unwrap()
}

/// A channel between two cells, as wide at both ends.
fn edge(from: (u32, u32), to: (u32, u32), width_dm: u32, discharge: u64) -> ChannelEdge {
    ChannelEdge {
        from: global(from.0, from.1),
        to: global(to.0, to.1),
        from_width_dm: width_dm,
        to_width_dm: width_dm,
        discharge: DischargeMilli::new(discharge),
    }
}

/// A river that seeps away where it rises.
fn spring(at: GlobalCell, discharge: u64) -> GlobalReach {
    GlobalReach {
        id: ReachId::point(at).unwrap(),
        from: at,
        to: at,
        receiving: ReceivingAccount::Lake(BasinId(1)),
        catchment: CatchmentId(1),
        drainage_cells: 1,
        annual_volume: Litres(0),
        mean_discharge: DischargeMilli::new(discharge),
    }
}

fn lake(cells: Vec<CellCoord>, surface: i32) -> Lake {
    Lake {
        global_id: BasinId(1),
        id: 1,
        surface: HeightMm::new(surface),
        depth_mm: 1,
        outlet: None,
        cells,
    }
}

/// The rows of the area image whose first cell is `origin`.
fn raster<'a>(
    cells: &'a AreaCells,
    terrain: Option<&'a AtlasTerrain>,
    edges: &[ChannelEdge],
    origin: GlobalCell,
    side: u32,
) -> Result<AreaRaster<'a>, RenderError> {
    let inputs = edges.iter().map(|e| {
        Ok(ChannelInput {
            from: e.from,
            to: e.to,
            from_width_dm: e.from_width_dm,
            to_width_dm: e.to_width_dm,
            discharge: e.discharge.raw(),
        })
    });
    let scale = match side {
        512 => AreaImageScale::Preview,
        4_096 => AreaImageScale::Detail,
        _ => AreaImageScale::Custom(ImageQuality::new(side)?),
    };
    AreaRaster::new_with_terrain(cells, terrain, inputs, origin, scale, &[])
}

/// The Classic image of an area at one pixel per cell.
fn area_png(cells: &AreaCells, objects: &AreaObjects) -> Result<Vec<u8>, RenderError> {
    render_area_png(cells, objects, global(0, 0), AreaImageScale::Preview)
}

/// The pixels of a PNG, and its width.
fn decode(png: &[u8]) -> (Vec<[u8; 3]>, usize) {
    let mut reader = png::Decoder::new(png).read_info().unwrap();
    let mut rgb = vec![0; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut rgb).unwrap();
    (rgb.as_chunks().0.to_vec(), frame.width as usize)
}
