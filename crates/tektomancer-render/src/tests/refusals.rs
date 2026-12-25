//! What the renderer refuses, and the bounds of its work.

use super::scene::{cells, channels, sky, terrain, wide_um, window, AREAS};
use super::{alone, area, area_png, at, cell, edge, global, lake, spring, SIDES};
use crate::atlas::axis_kernel;
use crate::atlas::AxisKernel::{Box, Linear};
use crate::AtlasChannelLook::Original;
use crate::*;
use tektomancer_core::hydrology::{ChannelEdge, GlobalReach};
use tektomancer_core::TerrainKind::{Lake as LakeCell, Land, Sea};
use tektomancer_core::{AreaCells, AreaCoord, AreaObjects, Cell, DischargeMilli, HeightMm, Lake};
use tektomancer_core::{TerrainField, TerrainPoint};

/// Why it was refused, without the kind of geometry or context it names.
fn why<T>(result: Result<T, RenderError>) -> String {
    let error = result.map_or_else(|e| e.to_string(), |_| "accepted".into());
    let reason = error.split_once(": ").map(|(_, reason)| reason.into());
    reason.unwrap_or(error)
}

/// Each direction is resolved once, and a corner lies outside the world just
/// when one of its sides does.
#[test]
fn a_halo_must_be_whole_and_consistent() {
    let land = AreaCells::flat(cell(Land, 500_000));
    // Bit k of `outside` puts the world's edge at side k.
    let build = |outside: u8| {
        let mut halo = AtlasHalo::new();
        for (k, (side, _, _)) in SIDES.into_iter().enumerate() {
            match outside >> k & 1 {
                1 => halo.mark_world_edge(side)?,
                _ => halo.copy_neighbor_with_lakes(side, &land, &[])?,
            }
        }
        AtlasTerrain::new_with_lakes(&land, &[], halo)
    };
    let whole = [0, 0xff, 0x83].map(|outside| why(build(outside)));
    assert_eq!(whole, ["accepted"; 3]);
    for outside in [0x03, 0x81, 0x02, 0x08, 0x20, 0x80, 0x06, 0x18, 0x60] {
        let refused = why(build(outside));
        assert!(refused.contains("diagonal contradicts"), "{outside:x}");
    }
    let unset = AtlasTerrain::new_with_lakes(&land, &[], AtlasHalo::new());
    assert_eq!(why(unset), "neighbor direction unset");
    for (side, _, _) in SIDES {
        let mut halo = AtlasHalo::new();
        halo.mark_world_edge(side).unwrap();
        let marked = halo.mark_world_edge(side);
        let copied = halo.copy_neighbor_with_lakes(side, &land, &[]);
        let twice = "neighbor direction already resolved";
        assert_eq!([marked, copied].map(why), [twice; 2]);
    }
}

/// A lake covers beds below its surface, each cell once.
#[test]
fn lakes_must_cover_their_beds() {
    let cells = area(|x, _| cell(if x == 1 { LakeCell } else { Land }, 0));
    let draw = |lakes: Vec<Lake>| {
        let mut objects = AreaObjects::empty();
        objects.lakes = lakes;
        why(area_png(&cells, &objects))
    };
    let held = |x, surface| lake(vec![at(x, 1)], surface);
    let uncovered = "saved lake surface does not cover its physical bed";
    assert_eq!(draw(vec![held(1, 1)]), "accepted");
    assert_eq!(draw(vec![held(1, 0)]), uncovered);
    assert_eq!(draw(vec![held(2, 1)]), uncovered);
    let twice = draw(vec![held(1, 1), held(1, 1)]);
    assert_eq!(twice, "duplicate lake cell membership");
    let many = 512 * 512 + 1;
    let flood = draw(vec![lake(vec![at(1, 1); many], 1)]);
    assert_eq!(flood, "area exceeds lake membership limit");
    let puddles = draw(vec![lake(vec![], 1); many]);
    assert_eq!(puddles, "area exceeds lake record limit");
}

/// Only the edge of the world lets a query leave the fine terrain; within
/// it, the window and the 1 km context must reach every sample.
#[test]
fn fine_terrain_must_reach_every_sample() {
    let (bounds, field) = window(AREAS[0], 100_000_000);
    let build = |bounds, field: &TerrainField, outer: bool, sky: Option<TerrainField>| {
        let mut halo = AtlasHalo::new();
        for (side, _, _) in SIDES {
            let copied = match outer {
                true => halo.mark_world_edge(side),
                false => halo.copy_neighbor_with_lakes(side, cells(AREAS[1]), &[]),
            };
            copied.unwrap();
        }
        let (cells, at, field) = (cells(AREAS[0]), AREAS[0], field.clone());
        why(match sky {
            Some(sky) => AtlasTerrain::new_with_fine_sky(cells, &[], halo, at, bounds, field, sky),
            None => AtlasTerrain::new_with_fine(cells, &[], halo, at, bounds, field),
        })
    };
    assert_eq!(build(bounds, &field, true, Some(sky())), "accepted");
    let extent = |min, max| build(AtlasFineWorldBounds { min, max }, &field, true, None);
    let reversed = extent(bounds.max, bounds.min);
    assert_eq!(reversed, "fine source bounds are reversed");
    let place = |x_um, y_um| TerrainPoint { x_um, y_um };
    // Inside the world, samples lie up to half a cell and a step beyond the
    // centres of the outer cells.
    let (corner, heights) = (
        place(-200_000_000, -200_000_000),
        vec![HeightMm::new(9); 516 * 516],
    );
    let wide = TerrainField::new(corner, 100_000_000, 516, 516, heights).unwrap();
    let reach = |[west, north, east, south]: [i64; 4]| {
        let (min, max) = (
            place(west - 150_000_000, north - 150_000_000),
            place(east + 51_250_000_000, south + 51_250_000_000),
        );
        build(AtlasFineWorldBounds { min, max }, &wide, false, None)
    };
    assert_eq!(reach([0; 4]), "accepted");
    let short = [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, -1, 0], [0, 0, 0, -1]];
    for (side, short) in ["west", "north", "east", "south"].into_iter().zip(short) {
        let refused = format!("fine query {side} of in-world source");
        assert_eq!(reach(short), refused);
    }
    let far = 51_100_000_000;
    let (first, last) = (place(0, 0), place(far, far));
    assert_eq!(extent(first, last), "accepted");
    let late = [place(1, 0), place(0, 1)].map(|min| extent(min, last));
    let early = [place(far - 1, far), place(far, far - 1)].map(|max| extent(first, max));
    let outside = "saved area centers lie outside fine source";
    assert_eq!([late, early], [[outside; 2]; 2]);
    let (_, elsewhere) = window(AREAS[1], 100_000_000);
    let short = build(bounds, &elsewhere, true, None);
    assert_eq!(short, "fine window omits pixel or derivative halo");
    let off = build(bounds, &field, true, Some(field.clone()));
    assert_eq!(off, "sky context is not on the global 1 km lattice");
    let heights = vec![HeightMm::new(0); 100 * 100];
    let small = TerrainField::new(first, 1_000_000_000, 100, 100, heights).unwrap();
    let low = build(bounds, &field, true, Some(small));
    assert_eq!(low, "sky context omits a horizon node");
}

/// A pixel is made of cells of its area, and of one beyond.
#[test]
fn pixels_outside_an_area_are_refused() {
    let terrain = alone(&AreaCells::flat(cell(Land, 0)), &[]);
    let fits = |kernel| {
        terrain
            .sample(kernel, Box { start: 0, end: 1 }, Land)
            .is_ok()
    };
    let linear = |(low, high_weight, denominator)| Linear {
        low,
        high_weight,
        denominator,
    };
    let held = [(-1, 0, 1), (511, 65_535, 65_536)].map(linear);
    let outside = [(-2, 0, 1), (512, 0, 1), (0, 1, 1), (0, 0, 65_537)].map(linear);
    assert_eq!((held.map(fits), outside.map(fits)), ([true; 2], [false; 4]));
    let boxes = [(511, 512), (511, 513), (1, 1)].map(|(start, end)| Box { start, end });
    assert_eq!(boxes.map(fits), [true, false, false]);
    let pixels = [(511, 512), (512, 512), (0, 0), (0, 32_769)];
    let kernels = pixels.map(|(pixel, side)| axis_kernel(pixel, side).is_ok());
    assert_eq!(kernels, [true, false, false, false]);
}

/// Close relief needs a formed area and a place within it.
#[test]
fn relief_outside_its_area_is_refused() {
    let geometry = ReliefGeometry {
        height_mm: 1,
        gradient_q12: (0, 0),
        concavity_mm: 0,
    };
    let shade = |recipe, x_um| {
        let terrain = terrain(AREAS[0], recipe, wide_um(recipe));
        why(terrain.relief_surface_colour((x_um, 1), 1_000_000, geometry, ReliefSurface::Land))
    };
    let (flat, far) = (shade(4, 1), shade(9, 90_000_000_000));
    assert_eq!(flat, "relief shading requires recipe-5 formed terrain");
    assert_eq!(far, "fine window omits requested height");
    assert_eq!(shade(9, 1), "accepted");
}

/// Why an area image and an overview of flat land refuse these objects.
fn refusals(objects: &AreaObjects) -> [String; 2] {
    let land = AreaCells::flat(cell(Land, 0));
    let load = |at| {
        let mut context = OverviewChannelContext::new(at, 1, 1)?;
        context.add_area(at, objects)?;
        Ok::<_, RenderError>((land.clone(), alone(&land, &[]), context.finish()?))
    };
    let (look, size, png) = ((Original, None), (64, 64), Vec::new());
    let overview = write_atlas_overview_png_with_channels_overlay(1, 1, size, png, look, load);
    [why(area_png(&land, objects)), why(overview)]
}

fn channel_refusals(edges: Vec<ChannelEdge>) -> [String; 2] {
    let mut objects = AreaObjects::empty();
    objects.channel_edges = edges;
    refusals(&objects)
}

/// A channel is a step between neighbours or a point, with a width and at
/// least 40 l/s, and two records of one step agree.
#[test]
fn impossible_channels_are_refused() {
    let step = |x, y, width, discharge| edge((10, 10), (x, y), width, discharge);
    let good = step(11, 11, 30, 40);
    let kept = channel_refusals(vec![good, good, step(10, 10, 30, 40)]);
    assert_eq!(kept, ["accepted"; 2]);
    let mut uneven = step(10, 10, 30, 40);
    uneven.to_width_dm = 31;
    let far = [step(12, 10, 30, 40), step(10, 12, 30, 40)];
    let area = "saved channel has invalid endpoints, width or discharge";
    let overview = "invalid saved channel endpoints or discharge";
    for bad in [uneven, far[0], far[1], step(11, 11, 30, 39)] {
        assert_eq!(channel_refusals(vec![bad]), [area, overview], "{bad:?}");
    }
    let thin = channel_refusals(vec![step(11, 11, 0, 40)]);
    assert_eq!(thin, [area, "saved channel has zero width"]);
    let conflict = channel_refusals(vec![good, step(11, 11, 30, 41)]);
    let disagree = "duplicate channel endpoints disagree about";
    assert!(conflict.iter().all(|why| why.starts_with(disagree)));
}

/// Counts are capped before they grow: 262,144 edges in an area and 4,096
/// shapes over a pixel.
#[test]
fn crowded_channels_are_refused() {
    let mut edges = vec![edge((10, 10), (11, 11), 30, 40); 262_144];
    assert_eq!(channel_refusals(edges.clone()), ["accepted"; 2]);
    edges.push(edges[0]);
    let [area, overview] = channel_refusals(edges);
    assert_eq!(area, "area channel halo exceeds 262144 edges");
    let limit = "Atlas overview context exceeds 262144 channel edges";
    assert_eq!(overview, limit);
    let wide = (0..4_097).map(|y| edge((255, y), (256, y), 90_000_000, 40));
    let [area, _] = channel_refusals(wide.collect());
    assert_eq!(area, "pixel exceeds 4096 candidate channel polygons");
}

/// The channels of an area come with those of every neighbour in the world.
#[test]
fn overview_channels_need_their_neighbours() {
    let (new, empty) = (OverviewChannelContext::new, AreaObjects::empty());
    let [first, right, below] = [AREAS[0], AREAS[1], AREAS[2]];
    let flat = [new(first, 0, 1), new(first, 79, 1), new(first, 1, 79)];
    let outside = [new(right, 1, 1), new(AreaCoord::new(0, -1), 1, 1)];
    for refused in flat.into_iter().chain(outside).map(why) {
        assert_eq!(refused, "invalid Atlas channel target rectangle");
    }
    let mut context = new(first, 3, 1).unwrap();
    for at in [AreaCoord::new(2, 0), below, AreaCoord::new(i32::MIN, 0)] {
        let refused = why(context.add_area(at, &empty));
        assert!(refused.ends_with("outside adjacent neighborhood"), "{at:?}");
    }
    context.add_area(first, &empty).unwrap();
    let twice = why(context.add_area(first, &empty));
    assert_eq!(twice, "duplicate Atlas channel context area");
    let missing = why(context.finish());
    assert_eq!(missing, "missing adjacent Atlas channel context");
    let mut done = channels(first);
    let late = [done.add_area(right, &empty), done.add_braided([])].map(why);
    assert_eq!(late, ["Atlas channel context already finished"; 2]);
    // The context of another area, and the shading of other cells.
    let [land, sea] = [Land, Sea].map(|kind| AreaCells::flat(cell(kind, 0)));
    let write = |shaded: &AreaCells, target| {
        let load = |_| Ok::<_, RenderError>((land.clone(), alone(shaded, &[]), channels(target)));
        let (look, size, png) = ((Original, None), (1_026, 1_026), Vec::new());
        why(write_atlas_overview_png_with_channels_overlay(
            2, 2, size, png, look, load,
        ))
    };
    let (other, mixed) = (write(&land, right), write(&sea, first));
    assert!(
        other.ends_with("target or completeness mismatch"),
        "{other}"
    );
    assert_eq!(mixed, "atlas terrain disagrees with saved cell class");
}

/// A point record names its own cell; below 40 l/s it is not drawn.
#[test]
fn a_spring_must_name_its_cell() {
    let draw = |discharge, change: fn(&mut GlobalReach)| {
        let mut reach = spring(global(10, 10), 40);
        reach.mean_discharge = DischargeMilli::new(discharge);
        change(&mut reach);
        let mut objects = AreaObjects::empty();
        objects.global.reaches.push(reach);
        refusals(&objects)
    };
    assert_eq!(draw(40, |_| ()), ["accepted"; 2]);
    assert_eq!(draw(39, |reach| reach.to.x += 1), ["accepted"; 2]);
    let ends = draw(40, |reach| reach.to.x += 1);
    assert_eq!(ends, ["invalid saved terminal point"; 2]);
    let moved = draw(40, |reach| (reach.from.x, reach.to.x) = (11, 11));
    assert_eq!(moved, ["invalid saved terminal point"; 2]);
    assert_eq!(draw(u64::MAX, |_| ()), ["terminal width overflow"; 2]);
}

/// Sizes are checked before an area is loaded; a failed load or writer ends
/// the image.
#[test]
fn impossible_overviews_are_refused() {
    let sea = AreaCells::flat(Cell::default());
    let load = |_| Ok::<_, RenderError>(sea.clone());
    let never = |_| -> Result<AreaCells, RenderError> { panic!("loaded") };
    let refuse = |wide, high, size| {
        why(write_overview_png_with_overlay(
            wide,
            high,
            size,
            Vec::new(),
            None,
            never,
        ))
    };
    let sizes = [
        RenderError::ExactOverviewDimensions,
        RenderError::OverviewDimensions,
    ];
    let [exact, buffered] = sizes.map(|error| why(Err::<(), _>(error)));
    for (wide, high) in [(0, 1), (1, 0), (79, 1), (1, 79)] {
        assert_eq!(refuse(wide, high, (99, 99)), exact, "{wide}x{high}");
        assert_eq!(why(OverviewRaster::new(wide, high, 48)), buffered);
        assert!(ObliqueReliefBuilder::new(wide, high).is_err());
    }
    for (width, height) in [(0, 9), (9, 32_769), (2, 9), (9, 2), (u32::MAX, 9)] {
        assert_eq!(refuse(3, 3, (width, height)), exact, "{width}x{height}");
    }
    for (wide, size) in [(1, (32_768, 1)), (78, (78, 1))] {
        write_overview_png_with_overlay(wide, 1, size, Vec::new(), None, load).unwrap();
    }
    for (wide, high, px) in [(1, 1, 0), (1, 1, 513), (78, 78, 103)] {
        assert_eq!(why(OverviewRaster::new(wide, high, px)), buffered, "{px}");
    }
    let mut raster = OverviewRaster::new(1, 1, 48).unwrap();
    raster.push(AREAS[0], &sea).unwrap();
    let twice = why(raster.push(AREAS[0], &sea));
    assert!(twice.contains("supplied more than once"), "{twice}");
    for at in [AREAS[1], AREAS[2], AreaCoord::new(-1, 0)] {
        assert_eq!(why(raster.push(at, &sea)), buffered, "{at:?}");
    }
    let lost = |_| Err::<AreaCells, _>(RenderError::OverviewDimensions);
    let failed = write_overview_png_with_overlay(1, 1, (9, 9), Vec::new(), None, lost);
    assert_eq!(why(failed), buffered);
    let readonly = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let readonly = std::fs::File::open(readonly).unwrap();
    let failed = write_overview_png_with_overlay(1, 1, (9, 9), readonly, None, load);
    assert!(matches!(failed, Err(RenderError::Png)));
    let mut builder = ObliqueReliefBuilder::new(1, 1).unwrap();
    let outside = why(builder.add_area(AREAS[1], &sea));
    assert_eq!(outside, "oblique relief area outside the world");
    let missing = why(builder.finish(DEFAULT_TILT_Q12));
    assert_eq!(missing, "oblique relief is missing an area");
}

/// 512 to 32,768 pixels, or thousands of 1,024; the short edge is rounded.
#[test]
fn image_sizes_are_read_and_fitted() {
    let read = |text: &str| text.parse().ok().map(ImageQuality::pixels);
    let good = ["512", " 513 ", "8k", "32K", "32768"].map(read);
    assert_eq!(good, [512, 513, 8_192, 32_768, 32_768].map(Some));
    for text in "0 511 32769 33k -512 8.5k 4294967295k high".split(' ') {
        assert_eq!(read(text), None, "{text}");
    }
    let fit = |pixels, wide, high| {
        let quality = ImageQuality::new(pixels).unwrap();
        quality.overview_dimensions(wide, high).ok()
    };
    assert_eq!(fit(32_768, 1, 1), Some((32_768, 32_768)));
    assert_eq!(fit(32_768, 19, 9), Some((32_768, 15_522)));
    assert_eq!(fit(512, 1, 78), Some((7, 512)));
    let refused = [(0, 1), (1, -1), (79, 1), (1, 79)];
    assert_eq!(refused.map(|(wide, high)| fit(512, wide, high)), [None; 4]);
}
