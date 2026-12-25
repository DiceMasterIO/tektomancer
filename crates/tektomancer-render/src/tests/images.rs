//! Digests of whole outputs: images of every look, recipe and scale, and the
//! JSON export.

use super::scene::{cells, channel_edges, channels, objects, terrain, wide_um, AREAS, FINE_UM};
use super::{area, at, global, golden, lake, raster, river, spring};
use crate::atlas::axis_kernel;
use crate::*;
use tektomancer_core::hydrology::*;
use tektomancer_core::{AreaObjects, Cover, DischargeMilli, GenerateConfig, HeightMm};
use tektomancer_core::{RiverSegment, Terminus, TerrainKind};

/// The Classic look, and the recipes the Atlas look tells apart.
const LOOKS: [Option<u16>; 7] = [None, Some(0), Some(2), Some(4), Some(5), Some(6), Some(9)];

/// The overview of a world of this recipe; none is the Classic look.
fn overview(recipe: Option<u16>, size: (u32, u32), oblique: bool) -> Vec<u8> {
    let mut png = Vec::new();
    let Some(recipe) = recipe else {
        let load = |at| Ok::<_, RenderError>(cells(at).clone());
        write_overview_png_with_overlay(2, 2, size, &mut png, None, load).unwrap();
        return png;
    };
    let load = |at| {
        let terrain = terrain(at, recipe, wide_um(recipe));
        Ok::<_, RenderError>((cells(at).clone(), terrain, channels(at)))
    };
    if oblique {
        let mut relief = ObliqueReliefBuilder::new(2, 2).unwrap();
        for at in AREAS {
            relief.add_area(at, cells(at)).unwrap();
        }
        let relief = relief.finish(DEFAULT_TILT_Q12).unwrap();
        write_atlas_overview_png_with_channels_oblique(2, 2, size, &mut png, &relief, load)
            .unwrap();
        return png;
    }
    let look = match recipe {
        0..=3 => AtlasChannelLook::Original,
        4 => AtlasChannelLook::Recipe4,
        _ => AtlasChannelLook::Formed,
    };
    write_atlas_overview_png_with_channels_overlay(2, 2, size, &mut png, (look, None), load)
        .unwrap();
    png
}

fn name(recipe: Option<u16>) -> String {
    recipe.map_or("classic".to_owned(), |recipe| format!("recipe {recipe}"))
}

/// Areas of uneven size, more rows than one band holds, and pixels finer than
/// a cell along one axis.
#[test]
fn overviews_are_pinned() {
    let mut cases = Vec::new();
    for recipe in LOOKS {
        let size = if recipe == Some(9) {
            (90, 301)
        } else {
            (91, 75)
        };
        cases.push((name(recipe), overview(recipe, size, false)));
    }
    for recipe in [None, Some(0), Some(9)] {
        let wide = overview(recipe, (1_030, 24), false);
        cases.push((name(recipe) + ", wide", wide));
    }
    let oblique = overview(Some(9), (91, 75), true);
    cases.push((name(Some(9)) + ", oblique", oblique));
    golden::check("overviews", cases);
}

/// Pixels that average the cells of an area along one axis or both.
fn averages(terrain: &AtlasTerrain) -> Vec<u8> {
    let mut held = Vec::new();
    for (wide, high) in [(90, 700), (700, 90), (90, 90)] {
        for (i, j) in (0..7).flat_map(|j| (0..7).map(move |i| (i, j))) {
            let x = axis_kernel(i * wide / 7, wide).unwrap();
            let y = axis_kernel(j * high / 7, high).unwrap();
            for class in [TerrainKind::Land, TerrainKind::Sea] {
                held.extend(terrain.sample(x, y, class).unwrap_or_default());
            }
        }
    }
    held
}

/// Rows of area images from one pixel per cell to 64, and a whole file. They
/// cross the river, a range, the coast and the dried basin.
#[test]
fn area_rows_are_pinned() {
    let mut cases = Vec::new();
    let edges = channel_edges();
    let views = [
        (AREAS[3], global(512, 512), [0, 40, 77, 208]),
        (AREAS[2], global(0, 512), [20, 78, 250, 290]),
    ];
    for (at, origin, rows) in views {
        for recipe in LOOKS {
            let terrain = recipe.map(|recipe| terrain(at, recipe, FINE_UM));
            let mut held = Vec::new();
            for side in [512, 700, 4_096, 32_768] {
                let mut raster = raster(cells(at), terrain.as_ref(), &edges, origin, side).unwrap();
                for row in rows {
                    let row = (row * side + side / 3) / 512;
                    held.extend(raster.row(row as usize).unwrap());
                }
            }
            held.extend(terrain.iter().flat_map(averages));
            cases.push((format!("{}, {}", name(recipe), at.dir_name()), held));
        }
    }
    let (at, origin, mut png) = (AREAS[3], global(512, 512), Vec::new());
    let (terrain, scale) = (terrain(at, 0, FINE_UM), AreaImageScale::Preview);
    let look = (Some(&terrain), None);
    render_area_png_to_with_overlay(cells(at), objects(at), origin, scale, look, &mut png).unwrap();
    cases.push(("recipe 0, file".to_owned(), png));
    golden::check("area_rows", cases);
}

/// Single points of the close map: every surface under heights, slopes,
/// hollows and pixel sizes that the images above do not combine. The lengths
/// of the lists share no factor, so their pairs all meet.
#[test]
fn relief_points_are_pinned() {
    use ReliefSurface::{Lake, Land, Sea};
    let heights = [
        -2_000, 500, 3_000, 9_000, 60_000, 700_000, 2_300_000, 4_400_000,
    ];
    let slopes = [(0, 0), (300, -200), (-900, 0), (0, 1_500), (0, -1_500)];
    let steep = [
        (2_500, 2_500),
        (-2_500, -2_500),
        (1_200, -3_000),
        (-9_000, 5_000),
    ];
    let slopes = [&slopes[..], &steep].concat();
    let hollows = [0, 9_000, -30_000, 90_000, -150_000];
    let pixels = [1, 3, 7, 13, 30, 80, 230].map(|metres| metres * 1_000_000);
    let lakes = [0, 800, 3_000, 10_000, 90_000].map(|depth_mm| Lake { depth_mm });
    let seas = [100, 900, 50_000, 5_000_000].map(|depth_mm| Sea { depth_mm });
    let surfaces = [&[Land; 4][..], &lakes, &seas].concat();
    let cases = [5, 6, 8, 9].map(|recipe| {
        let terrain = terrain(AREAS[2], recipe, wide_um(recipe));
        let mut colours = Vec::new();
        for i in 0..8_000_usize {
            let geometry = ReliefGeometry {
                height_mm: heights[i % 8],
                gradient_q12: slopes[i % 9],
                concavity_mm: hollows[i % 5],
            };
            let place = |stride: i64| i64::try_from(i).unwrap() * stride % 51_200_000 * 1_000;
            let at = (place(7_919_003), 51_200_000_000 + place(3_301_009));
            let found =
                terrain.relief_surface_colour(at, pixels[i % 7], geometry, surfaces[i % 13]);
            colours.extend(found.unwrap());
        }
        (format!("recipe {recipe}"), colours)
    });
    golden::check("relief", cases);
}

/// Every cover, river end and water account. Identities and litres are text:
/// they exceed the whole numbers many JSON readers keep.
#[test]
fn the_json_export_is_pinned() {
    let cells = area(|x, y| {
        let [a, b] = [x, y].map(|v| v.to_le_bytes()[0]);
        let kind = TerrainKind::from_u8(b % 3).unwrap();
        let mut cell = river(kind, i32::from(x) * 999 - 99_999, u64::from(y) * 1_000_003);
        cell.cover = Cover::from_u8(a % 7).unwrap();
        (cell.watercourse_order, cell.wetness) = (a, b);
        (cell.slope_milli_deg, cell.aspect_deg) = (x * 97, y % 360);
        (cell.drainage_area_cells, cell.height_above_river_dm) = (u32::from(x) << 20, y * 127);
        cell
    });
    let (from, to, receiving) = (global(9, 40_000), global(10, 40_001), ReceivingAccount::Sea);
    let [flow, still] = [1 << 40, 0].map(DischargeMilli::new);
    let mut objects = AreaObjects::empty();
    objects.channel_edges = channel_edges();
    let rivers = (0..6_u8).map(|k| RiverSegment {
        global_id: ReachId(u64::MAX - u64::from(k)),
        id: u32::from(k) + 1,
        order: k,
        width_dm: 70_000,
        discharge: flow,
        feeds: (k == 0).then_some(2),
        ends: Terminus::from_u8(k).unwrap(),
        course: vec![at(511, 0), at(510, 1)],
    });
    objects.rivers = rivers.collect();
    objects.lakes.push(lake(vec![at(3, 2), at(4, 2)], 1_028));
    objects.lakes[0].outlet = Some(at(4, 3));
    let spill = SpillConnection {
        from,
        to: Some(to),
        sill: HeightMm::new(-7),
        receiving,
    };
    objects.global.lakes.push(GlobalLake {
        basin: BasinId(8),
        surface: HeightMm::new(5),
        deepest_bed: HeightMm::new(-5),
        submerged_cells: 6,
        outlet: Some(spill),
        annual_outflow: Litres(1),
        mean_outflow: still,
    });
    objects.global.catchments.push(AnnualCatchment {
        catchment: CatchmentId(7),
        terminal: to,
        contributing_cells: 3,
        basin: Some(BasinId(4)),
        representative_lake: Some(BasinId(8)),
        potential_spill: Some(spill),
        receiving: ReceivingAccount::Lake(BasinId(9)),
    });
    objects.global.crossings.push(SharedCrossing {
        id: CrossingId {
            low: from,
            high: to,
        },
        from: to,
        to: from,
        reach: ReachId(3),
        catchment: CatchmentId(7),
        drainage_cells: 2,
        annual_volume: Litres(u128::MAX),
        mean_discharge: flow,
        receiving: ReceivingAccount::Reach(ReachId(1 << 63)),
    });
    let junction = ReceivingAccount::Junction(JunctionId::at(to));
    for receiving in [receiving, junction, ReceivingAccount::DomainExport] {
        objects.global.reaches.push(GlobalReach {
            receiving,
            ..spring(from, 40)
        });
    }
    let world = serde_json::json!({
        "format_version": 4, "arda_version": "", "seed": u64::MAX, "areas_wide": 2, "areas_high": 4,
        "config": GenerateConfig::MICRO, "stats": {"land_fraction_permille": 1, "area_count": 8,
        "settlement_count": 0, "named_river_count": 0, "river_count": 0},
    });
    let world = serde_json::from_value(world).unwrap();
    let json = area_json(&world, 1, -3, &cells, &objects).unwrap();
    assert!(json.contains(r#""global_reach_id": "9223372036854775808""#));
    golden::check("json", [("area".to_owned(), json.into_bytes())]);
}
