//! What holds of any image: areas and bands join, overlays touch only what
//! they paint, and saved water keeps its pixels.

use super::scene::{cells, channel_edges, objects, terrain, wide_um, AREAS, FINE_UM};
use super::{alone, area, area_png, at, cell, decode, edge, global, lake, raster, river, SIDES};
use crate::atlas::{axis_kernel, AxisKernel};
use crate::carto::{lake_colour, land_colour, river_band_colour, sea_colour, RiverBand};
use crate::carto::{LAKE_FILL, OVERVIEW_SEA};
use crate::AtlasChannelLook::{Original, Recipe4};
use crate::*;
use std::sync::Mutex;
use tektomancer_core::hydrology::ChannelEdge;
use tektomancer_core::TerrainKind::{Lake as LakeCell, Land, Sea};
use tektomancer_core::{AreaCells, AreaCoord, AreaObjects};

/// Half way between a cell and the next.
const fn half(low: i16) -> AxisKernel {
    AxisKernel::Linear {
        low,
        high_weight: 512,
        denominator: 1_024,
    }
}

/// A place on the edge between areas has one colour, whichever draws it, and
/// a river one course.
#[test]
fn neighbours_agree_along_their_edges() {
    // Cells 511 and 512, seen from either side.
    let (last, first) = (half(511), half(-1));
    for recipe in [0, 4, 5, 9] {
        let areas = AREAS.map(|at| terrain(at, recipe, wide_um(recipe)));
        let same = |views: &[(usize, AxisKernel, AxisKernel)]| {
            for class in [Land, Sea, LakeCell] {
                let seen = |&(i, x, y): &(usize, _, _)| areas[i].sample(x, y, class).ok();
                let seen: Vec<_> = views.iter().map(seen).collect();
                assert_eq!(seen, vec![seen[0]; views.len()], "{recipe}: {views:?}");
            }
        };
        for i in 0..512 {
            let i = axis_kernel(i, 512).unwrap();
            same(&[(0, last, i), (1, first, i)]);
            same(&[(2, last, i), (3, first, i)]);
            same(&[(0, i, last), (2, i, first)]);
            same(&[(1, i, last), (3, i, first)]);
        }
        same(&[(0, last, last), (1, first, last), (2, last, first)]);
        same(&[(0, last, last), (3, first, first)]);
    }
    let sides = [AREAS[2], AREAS[3]].map(|at| terrain(at, 5, FINE_UM));
    let nodes = channel_edges().into_iter().map(|edge| edge.from);
    for node in nodes.filter(|node| node.x.abs_diff(512) < 4) {
        let [west, east] = [0, 1].map(|side| sides[side].channel_offset_um(node));
        assert_eq!(west, east, "{node:?}");
    }
}

/// An area knows two cells of each neighbour: at its corners it shows what
/// areas with those corners inside show.
#[test]
fn an_area_sees_across_its_borders() {
    let noise = |x: u32, y: u32| {
        let bits = x.wrapping_mul(0x9E37_79B9) ^ y.wrapping_mul(0x85EB_CA6B);
        let bytes = (bits ^ bits >> 13).wrapping_mul(0xC2B2_AE35).to_le_bytes();
        let kind = [Land, Land, Sea, LakeCell][usize::from(bytes[0] % 4)];
        let mut cell = cell(kind, i32::from(bytes[1]) * 9_000 - 1_000_000);
        [_, cell.wetness, cell.moisture, cell.forest_density] = bytes;
        cell
    };
    // The cells from x,y on, and their lakes.
    let place = |x: u32, y: u32| {
        let cells = area(|cx, cy| noise(x + u32::from(cx), y + u32::from(cy)));
        let all = (0..512).flat_map(|y| (0..512).map(move |x| at(x, y)));
        let wet = all.filter(|c| cells.get(*c).terrain == LakeCell).collect();
        (cells, [lake(wet, 2_000_000)])
    };
    let mut halo = AtlasHalo::new();
    for (side, dx, dy) in SIDES {
        let [x, y] = [dx, dy].map(|d| u32::try_from(d + 1).unwrap() * 512);
        let (cells, lakes) = place(x, y);
        halo.copy_neighbor_with_lakes(side, &cells, &lakes).unwrap();
    }
    let (cells, lakes) = place(512, 512);
    let middle = AtlasTerrain::new_with_lakes(&cells, &lakes, halo).unwrap();
    for (x, y) in [(256, 256), (768, 256), (256, 768), (768, 768)] {
        let (cells, lakes) = place(x, y);
        let around = alone(&cells, &lakes);
        for (i, j) in (0..8).flat_map(|j| (0..8).map(move |i| (i, j))) {
            // A place in both: inwards from the corner, 256 cells into `around`.
            let kernels = |start, i: i16| match start {
                256 => [half(i - 1), half(i + 255)],
                _ => [half(511 - i), half(255 - i)],
            };
            let ([mx, ax], [my, ay]) = (kernels(x, i), kernels(y, j));
            for class in [Land, Sea, LakeCell] {
                let seen = [middle.sample(mx, my, class), around.sample(ax, ay, class)];
                let [seen, own] = seen.map(Result::ok);
                assert_eq!(seen, own, "{x},{y}: {i},{j} {class:?}");
            }
        }
    }
}

/// A world that does not change southwards has equal rows, over the edges of
/// areas and of the bands an overview is drawn in.
#[test]
fn bands_and_areas_join_without_seams() {
    let columns = area(|x, _| match x {
        0..=60 => cell(Sea, -40_000),
        100 => river(Land, 300_000, 90_000),
        _ => cell(Land, 1_000 * i32::from(x)),
    });
    let mut channel = AreaObjects::empty();
    let steps = (0..1_023).map(|y| edge((100, y), (100, y + 1), 900, 90_000));
    channel.channel_edges = steps.collect();
    let trunk = river_band_colour(RiverBand::Dark);
    for look in [None, Some(Original), Some(Recipe4)] {
        let (mut png, size) = (Vec::new(), (70, 1_100));
        if let Some(look) = look {
            let load = |at| {
                let mut context = OverviewChannelContext::new(at, 1, 2)?;
                context.add_area(AreaCoord::new(0, 0), &channel)?;
                context.add_area(AreaCoord::new(0, 1), &channel)?;
                Ok::<_, RenderError>((columns.clone(), alone(&columns, &[]), context.finish()?))
            };
            let look = (look, None);
            write_atlas_overview_png_with_channels_overlay(1, 2, size, &mut png, look, load)
                .unwrap();
        } else {
            let load = |_| Ok::<_, RenderError>(columns.clone());
            write_overview_png_with_overlay(1, 2, size, &mut png, None, load).unwrap();
        }
        let (pixels, width) = decode(&png);
        let rows: Vec<_> = pixels.chunks(width).skip(5).take(1_090).collect();
        assert!(rows.iter().all(|row| row == &rows[0]), "{look:?}");
        // The river lies in pixel 13; the Classic look widens it by one.
        let wide = [13, 14, 15].map(|x| rows[0][x] == trunk);
        assert_eq!(wide, [look.is_none(), look.is_none(), false]);
        assert_ne!(rows[0][13], rows[0][20]);
    }
}

#[test]
fn both_overview_writers_agree() {
    for px in [7, 150] {
        let mut buffered = OverviewRaster::new(2, 2, px).unwrap();
        for at in AREAS.into_iter().rev() {
            buffered.push(at, cells(at)).unwrap();
        }
        let (mut streamed, size) = (Vec::new(), (2 * px, 2 * px));
        let load = |at| Ok::<_, RenderError>(cells(at).clone());
        write_overview_png_with_overlay(2, 2, size, &mut streamed, None, load).unwrap();
        let [buffered, streamed] = [buffered.finish().unwrap(), streamed].map(|png| decode(&png));
        assert!(buffered == streamed, "{px}");
    }
}

/// A pixel shows the strongest river in it, or a lake that covers a quarter
/// of it, and a trunk spreads to the right and down.
#[test]
fn a_pixel_shows_its_strongest_feature() {
    let draw = |cells: [&AreaCells; 4]| {
        let mut raster = OverviewRaster::new(2, 2, 1).unwrap();
        for (at, cells) in AREAS.into_iter().zip(cells) {
            raster.push(at, cells).unwrap();
        }
        decode(&raster.finish().unwrap()).0
    };
    let [dry, sea] = [cell(Land, 321_000), cell(Sea, -9)].map(AreaCells::flat);
    let [below, light, mid] =
        [3_999, 4_000, 20_000].map(|q| AreaCells::flat(river(Land, 321_000, q)));
    let trunk = |lake: u16| {
        area(|x, y| match (x, y) {
            _ if x < lake && y < 256 => cell(LakeCell, 0),
            (511, 511) => river(Land, 0, 80_000),
            (510, _) => river(Land, 0, 79_999),
            _ => cell(Sea, 0),
        })
    };
    let [thin, river, dark] =
        [RiverBand::Light, RiverBand::Mid, RiverBand::Dark].map(river_band_colour);
    let land = land_colour(321_000);
    let shares = draw([&trunk(256), &light, &dry, &sea]);
    assert_eq!(shares, [LAKE_FILL, thin, land, OVERVIEW_SEA]);
    let spread = draw([&trunk(255), &sea, &dry, &mid]);
    assert_eq!(spread, [dark, dark, dark, river]);
    let narrow = draw([&mid, &below, &sea, &dry]);
    assert_eq!(narrow, [river, land, OVERVIEW_SEA, land]);
}

/// Paints the diagonal, and notes the first row and the count of each call.
struct Diagonal(Mutex<Vec<(u32, usize)>>);

impl BandOverlay for Diagonal {
    fn paint(&self, y0: u32, rows: &mut [u8], width: u32) -> Result<(), RenderError> {
        let rows = rows.chunks_mut(width as usize * 3);
        self.0.lock().unwrap().push((y0, rows.len()));
        for (y, row) in (y0 as usize..width as usize).zip(rows) {
            row[y * 3..y * 3 + 3].copy_from_slice(&[255, 0, 0]);
        }
        Ok(())
    }
}

/// An overlay is given every row once, in order, in groups of bounded size,
/// and an image changes only where it paints.
#[test]
fn overlays_only_touch_what_they_paint() {
    let (cells, objects) = (cells(AREAS[0]), objects(AREAS[0]));
    let draw = |overview: bool, overlay: Option<&dyn BandOverlay>| {
        let mut png = Vec::new();
        if overview {
            let load = |_| Ok::<_, RenderError>(cells.clone());
            write_overview_png_with_overlay(1, 1, (300, 600), &mut png, overlay, load).unwrap();
        } else {
            let (origin, scale, look) = (global(0, 0), AreaImageScale::Preview, (None, overlay));
            render_area_png_to_with_overlay(cells, objects, origin, scale, look, &mut png).unwrap();
        }
        png
    };
    assert!(area_png(cells, objects).unwrap() == draw(false, None));
    let bands = vec![(0, 256), (256, 256), (512, 88)];
    let groups = (0..8).map(|i| (i * 64, 64)).collect();
    for (overview, calls) in [(true, bands), (false, groups)] {
        let overlay = Diagonal(Mutex::default());
        let (painted, width) = decode(&draw(overview, Some(&overlay)));
        assert_eq!(overlay.0.into_inner().unwrap(), calls);
        let (mut plain, _) = decode(&draw(overview, None));
        (0..width).for_each(|x| plain[x * width + x] = [255, 0, 0]);
        assert!(plain == painted);
    }
}

/// A channel is drawn on land only, from the neighbouring area as well, and
/// neither the order of its edges nor the rows asked for matter.
#[test]
fn channels_cover_land_and_nothing_else() {
    let ground = area(|x, y| match (x, y) {
        (10, 10) => cell(Sea, -2_000),
        (12, 10) => cell(LakeCell, 0),
        _ => cell(Land, 180_000),
    });
    let draw = |edges: &[ChannelEdge], origin, side| {
        let rows = |step| {
            let mut raster = raster(&ground, None, edges, origin, side).unwrap();
            let row = |y| raster.row(y).unwrap().as_chunks::<3>().0.to_vec();
            let rows = (0..side as usize).step_by(step).map(row);
            rows.collect::<Vec<_>>()
        };
        let every = rows(1);
        assert!(rows(5).iter().eq(every.iter().step_by(5)));
        every
    };
    let (origin, wide) = (global(0, 0), |from, to| edge(from, to, 1_500, 1_000));
    let mut edges = vec![wide((8, 10), (9, 10)), wide((9, 10), (10, 10))];
    edges.push(wide((10, 10), (11, 11)));
    edges.push(edge((11, 11), (12, 11), 10, 40));
    let (wet, dry) = (draw(&edges, origin, 512), draw(&[], origin, 512));
    let changed = |&(x, y): &(usize, usize)| wet[y][x] != dry[y][x];
    assert!([(8, 10), (9, 10), (11, 11), (12, 11)].iter().all(changed));
    assert!(![(11, 12), (10, 10), (12, 10)].iter().any(changed));
    assert_eq!([wet[10][10], wet[10][12]], [sea_colour(-2_000), LAKE_FILL]);
    edges.reverse();
    edges.push(edges[0]);
    assert!(draw(&edges, origin, 512) == wet);
    // The next area to the right sees a strip that starts beyond its edge.
    let halo = [edge((511, 10), (511, 11), 2_000, 90_000)];
    let image = draw(&halo, global(512, 0), 700);
    let dry = [0, 3].map(|x| image[14][x] == land_colour(180_000));
    assert_eq!(dry, [false, true]);
}

/// A saved lake is coloured by its depth, any other by one tint.
#[test]
fn lakes_show_their_depth() {
    let colours = [0, 13, 28, 3_000, u32::MAX].map(lake_colour);
    let shallow = [[58, 137, 180], [57, 135, 178], [56, 132, 176]];
    assert_eq!((&colours[..3], colours[3]), (&shallow[..], [22, 68, 126]));
    assert_eq!(colours[3], colours[4]);
    let cells = area(|x, _| cell(if x == 5 { LakeCell } else { Land }, 1_000));
    let mut objects = AreaObjects::empty();
    objects.lakes.push(lake(vec![at(5, 7)], 1_028));
    // An Atlas shading without depths takes them from the objects.
    for terrain in [None, Some(&alone(&cells, &[]))] {
        let (mut png, origin, scale) = (Vec::new(), global(0, 0), AreaImageScale::Preview);
        let look = (terrain, None);
        render_area_png_to_with_overlay(&cells, &objects, origin, scale, look, &mut png).unwrap();
        let (pixels, width) = decode(&png);
        let shown = [7, 8].map(|y| pixels[y * width + 5]);
        assert_eq!(shown, [colours[2], LAKE_FILL]);
    }
}

/// Between cells the coast follows the signed heights, unless a one-cell
/// island or strait, a chequered corner, a lake or a tie leaves it to the
/// saved cell. Channels and colours share the decision.
#[test]
fn the_coast_follows_the_saved_heights() {
    // Six pixels of four per cell, on both sides of the edge of cell 100.
    let along = |cells: &AreaCells, y: u16| {
        let terrain = alone(cells, &[]);
        [401, 402, 403, 404, 405, 406].map(|x: u16| {
            let owner = at(x / 4, y / 4);
            let [x, y] = [x, y].map(|pixel| axis_kernel(pixel.into(), 2_048).unwrap());
            let class = terrain.contour_class(x, y, owner, cells.get(owner).terrain);
            class.unwrap()
        })
    };
    let (land, sea) = (|mm| cell(Land, mm), |mm| cell(Sea, mm));
    let coast = |sea, land| area(move |x, _| if x > 100 { land } else { sea });
    let strip = |strip, rest| area(move |x, _| if x == 100 { strip } else { rest });
    let high = coast(sea(-1), land(100_000));
    let deep = coast(sea(-100_000), land(1));
    assert_eq!(along(&high, 400), [Sea, Land, Land, Land, Land, Land]);
    assert_eq!(along(&deep, 400), [Sea, Sea, Sea, Sea, Sea, Land]);
    // Heights of the wrong sign count as one, and a tie three or five eighths
    // of the way across is left to the cell.
    for (below, above) in [(5, -5), (-3, 5), (-5, 3)] {
        let shore = along(&coast(sea(below), land(above)), 400);
        assert_eq!(shore, [Sea, Sea, Sea, Land, Land, Land], "{below} {above}");
    }
    let island = strip(land(1), sea(i32::MIN));
    let strait = strip(sea(0), land(i32::MAX));
    assert_eq!(along(&island, 400), [Land, Land, Land, Sea, Sea, Sea]);
    assert_eq!(along(&strait, 400), [Sea, Sea, Sea, Land, Land, Land]);
    let corner = |last| {
        let corner = area(move |x, y| match (x > 100, y > 100) {
            (true, true) => last,
            (false, false) => cell(Sea, -1),
            _ => cell(Land, 100_000),
        });
        along(&corner, 403)[2]
    };
    let corners = [sea(-1), cell(LakeCell, 0), land(100_000)].map(corner);
    assert_eq!(corners, [Sea, Sea, Land]);
    // The half of sea cell 100 that is drawn as land shows the river.
    let terrain = alone(&high, &[]);
    let row = |edges: &[ChannelEdge]| {
        let mut raster = raster(&high, Some(&terrain), edges, global(0, 0), 4_096).unwrap();
        raster.row(804).unwrap().as_chunks::<3>().0.to_vec()
    };
    let river = [edge((100, 100), (101, 100), 2_000, 90_000)];
    let (wet, dry) = (row(&river), row(&[]));
    assert!((0..4_096).filter(|&x| wet[x] != dry[x]).eq(804..812));
}

/// The close map is lit from the north-west, high crests are white, and seas
/// and lakes darken with depth.
#[test]
fn relief_reads_as_light_snow_and_depth() {
    use ReliefSurface::{Lake, Land, Sea};
    let terrain = terrain(AREAS[2], 9, wide_um(9));
    let light = |height_mm, gradient_q12, surface| {
        let geometry = ReliefGeometry {
            height_mm,
            gradient_q12,
            concavity_mm: 0,
        };
        let at = (10_000_000_000, 70_000_000_000);
        let colour = terrain.relief_surface_colour(at, 100_000_000, geometry, surface);
        colour.unwrap().map(u32::from).iter().sum::<u32>()
    };
    // Ground that rises to the south-east faces the north-west.
    let slopes = [-900, 0, 900].map(|rise| light(300_000, (rise, rise), Land));
    assert!(slopes.is_sorted_by(|a, b| a < b), "{slopes:?}");
    let crest = light(4_800_000, (0, 0), Land);
    assert!(crest > 3 * 200, "{crest}");
    let seas = [5_000, 100_000, 900_000].map(|depth_mm| light(-1, (0, 0), Sea { depth_mm }));
    let lakes = [500, 9_000, 90_000].map(|depth_mm| light(1, (0, 0), Lake { depth_mm }));
    for depths in [seas, lakes] {
        assert!(depths.is_sorted_by(|a, b| a > b), "{depths:?}");
    }
}

/// Ground moves north by its height times the tilt, and the sea stays.
#[test]
fn the_oblique_view_lifts_the_land() {
    let mut builder = ObliqueReliefBuilder::new(1, 1).unwrap();
    let (sea, land) = (cell(Sea, -9), cell(Land, 1_000_000));
    let plateau = area(|x, _| if x < 256 { sea } else { land });
    builder.add_area(AREAS[0], &plateau).unwrap();
    let relief = builder.finish(DEFAULT_TILT_Q12).unwrap();
    let shift = |x: i64| relief.shift_mm(x << 16, 300 << 16);
    let lifted = 1_000_000 * DEFAULT_TILT_Q12 / 4_096;
    assert!(shift(100) == 0 && (lifted - 50..=lifted).contains(&shift(400)));
}
