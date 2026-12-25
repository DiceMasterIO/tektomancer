//! Stored river and lake forms for each area (logic/02 §world-water
//! publication, goals 8-13).
//!
//! Each river segment gets its hydraulic geometry from its saved mean
//! discharge (width `4 m × Q^0.5`, depth `0.3 m × Q^0.4`), its sinuosity
//! and slope measured on the saved 100 m course, and a planform: braided
//! where formation built a braidplain under at least half of its course,
//! meandering where the measured sinuosity reaches 1.25 below the
//! braiding slope (steeper sinuous courses follow winding valleys), and
//! straight otherwise. Each lake fragment gets the origin of the formation sink it
//! holds and whether its connected lake is terminal (no annual outflow, so
//! evaporation-balanced and saline). Deltas and dolines are listed by the
//! area holding them. Recipe 7 adds the arid terminal origin (a terminal lake
//! in a basin formation found arid) and the playa runs of dry arid-basin
//! floors (logic/02 §world-water arid basins).

use std::collections::BTreeMap;

use tektomancer_core::hydrology::{channel_width_dm, GlobalLake};
use tektomancer_core::water::{
    bankfull_depth_cm, AreaWater, ChannelPattern, DeltaForm, Doline, LakeForm, LakeOrigin, PanKind,
    PanRun, SegmentForm, Thalweg,
};
use tektomancer_core::{AreaCells, AreaCoord, AreaObjects, BasinId, CellCoord, Litres, AREA_CELLS};

use crate::formation::water::{SinkKind, WaterFeatures};

/// Measured sinuosity at which a single-thread course counts as meandering, ‰.
pub const MEANDERING_PERMILLE: u16 = 1_250;
const CELL_UM: i64 = 100_000_000;

fn global_cell(x_um: i64, y_um: i64) -> (i64, i64) {
    (
        (x_um + CELL_UM / 2).div_euclid(CELL_UM),
        (y_um + CELL_UM / 2).div_euclid(CELL_UM),
    )
}

/// Which origin names a lake holding several sinks: the arid terminal
/// basin, then the tectonic basin, then the smaller forms it contains.
fn rank(o: LakeOrigin) -> u8 {
    match o {
        LakeOrigin::AridTerminal => 0,
        o => o as u8 + 1,
    }
}

fn origin_of(kind: SinkKind) -> LakeOrigin {
    match kind {
        SinkKind::Tectonic => LakeOrigin::Tectonic,
        SinkKind::Glacial => LakeOrigin::Glacial,
        SinkKind::Oxbow => LakeOrigin::Oxbow,
        SinkKind::Karst => LakeOrigin::Karst,
        SinkKind::AridTerminal => LakeOrigin::AridTerminal,
    }
}

/// Forms of one area. Lake origins found here are also recorded by basin
/// in `origins`, so fragments of a lake whose sink lies in another area can
/// be resolved by [`resolve_origins`].
#[must_use]
pub fn area_water(
    area: AreaCoord,
    cells: &AreaCells,
    objects: &AreaObjects,
    features: &WaterFeatures,
    lakes: &[GlobalLake],
    origins: &mut BTreeMap<BasinId, LakeOrigin>,
) -> AreaWater {
    let (ox, oy) = (i64::from(area.x) * 512, i64::from(area.y) * 512);
    let global = |c: CellCoord| (i64::from(c.x()) + ox, i64::from(c.y()) + oy);
    let local = |x: i64, y: i64| {
        let (lx, ly) = (x - ox, y - oy);
        if (0..i64::from(AREA_CELLS)).contains(&lx) && (0..i64::from(AREA_CELLS)).contains(&ly) {
            CellCoord::new(u16::try_from(lx).ok()?, u16::try_from(ly).ok()?)
        } else {
            None
        }
    };
    let braided = |c: CellCoord| -> Option<u32> {
        let (x, y) = global(c);
        let key = (u32::try_from(x).ok()?, u32::try_from(y).ok()?);
        let i = features
            .braided_cells
            .binary_search_by_key(&key, |&(bx, by, _)| (bx, by))
            .ok()?;
        Some(features.braided_cells[i].2)
    };
    let mut out = AreaWater::default();
    let windows = tektomancer_core::water::course_windows(&objects.rivers);
    for (r, win) in objects.rivers.iter().zip(&windows) {
        let sin = win.sinuosity_permille;
        let drop = i64::from(cells.get(win.first).height.raw())
            - i64::from(cells.get(win.last).height.raw());
        // mm over run × 100 m (run in thousandths of a cell): ppm.
        let slope = drop.max(0) * 10_000 / win.run_permille.max(1);
        let belts: Vec<u32> = r.course.iter().filter_map(|&c| braided(c)).collect();
        let width = channel_width_dm(r.discharge).unwrap_or(u32::MAX);
        let pattern = if belts.len() * 2 >= r.course.len() && !belts.is_empty() {
            ChannelPattern::Braided
        } else if sin >= MEANDERING_PERMILLE
            && slope < i64::from(tektomancer_core::water::braiding_slope_ppm(r.discharge))
        {
            ChannelPattern::Meandering
        } else {
            ChannelPattern::Straight
        };
        out.segments.push(SegmentForm {
            pattern,
            bankfull_width_dm: width,
            bankfull_depth_cm: bankfull_depth_cm(r.discharge).unwrap_or(u32::MAX),
            belt_width_dm: if pattern == ChannelPattern::Braided {
                belts
                    .iter()
                    .copied()
                    .max()
                    .unwrap_or(0)
                    .saturating_mul(10)
                    .max(width)
            } else {
                width
            },
            sinuosity_permille: sin,
            slope_ppm: u32::try_from(slope).unwrap_or(u32::MAX),
        });
    }
    for l in &objects.lakes {
        let mut origin = LakeOrigin::Unclassified;
        for s in &features.sinks {
            let reach = s.radius_um + CELL_UM;
            let hit = l.cells.iter().any(|&c| {
                let (x, y) = global(c);
                let (dx, dy) = (
                    i128::from(x * CELL_UM - s.x_um),
                    i128::from(y * CELL_UM - s.y_um),
                );
                dx * dx + dy * dy <= i128::from(reach) * i128::from(reach)
            });
            if hit {
                let o = origin_of(s.kind);
                if origin == LakeOrigin::Unclassified || rank(o) < rank(origin) {
                    origin = o;
                }
            }
        }
        let terminal = lakes
            .iter()
            .find(|g| g.basin == l.global_id)
            .is_some_and(|g| g.annual_outflow == Litres(0));
        // An arid basin whose lake nevertheless spills is a tectonic lake.
        if origin == LakeOrigin::AridTerminal && !terminal {
            origin = LakeOrigin::Tectonic;
        }
        if origin != LakeOrigin::Unclassified {
            let e = origins.entry(l.global_id).or_insert(origin);
            if rank(origin) < rank(*e) {
                *e = origin;
            }
        }
        out.lakes.push(LakeForm {
            origin,
            terminal,
            saline: terminal,
        });
    }
    for d in &features.deltas {
        let (x, y) = global_cell(d.apex_um.0, d.apex_um.1);
        if let Some(apex) = local(x, y) {
            out.deltas.push(DeltaForm {
                apex,
                radius_m: u32::try_from(d.radius_m).unwrap_or(u32::MAX),
                catchment_km2: u32::try_from(d.catchment_km2).unwrap_or(u32::MAX),
            });
        }
    }
    out.pans = pan_runs(area, cells, &features.pan_cells);
    for d in &features.dolines {
        let (x, y) = global_cell(d.x_um, d.y_um);
        if let Some(at) = local(x, y) {
            if cells.get(at).terrain == tektomancer_core::TerrainKind::Land {
                out.dolines.push(Doline {
                    at,
                    radius_dm: u16::try_from(d.radius_mm / 100).unwrap_or(u16::MAX),
                    depth_dm: u16::try_from(d.depth_mm / 100).unwrap_or(u16::MAX),
                });
            }
        }
    }
    out
}

/// Row runs of the dry playa cells of `area` (lake and sea cells hold
/// water, not a pan), sorted by `(y, x0)`. `pan_cells` is sorted
/// ([`WaterFeatures::index`]).
fn pan_runs(area: AreaCoord, cells: &AreaCells, pan_cells: &[(u32, u32, u8)]) -> Vec<PanRun> {
    let side = u32::from(AREA_CELLS);
    let (Ok(ox), Ok(oy)) = (u32::try_from(area.x), u32::try_from(area.y)) else {
        return Vec::new();
    };
    let (ox, oy) = (ox * side, oy * side);
    let mut runs: Vec<PanRun> = Vec::new();
    let lo = pan_cells.partition_point(|c| (c.0, c.1) < (ox, 0));
    let mut local: Vec<(u16, u16, PanKind)> = pan_cells[lo..]
        .iter()
        .take_while(|c| c.0 < ox + side)
        .filter(|c| (oy..oy + side).contains(&c.1))
        .filter_map(|&(x, y, k)| {
            let (lx, ly) = (
                u16::try_from(x.checked_sub(ox)?).ok()?,
                u16::try_from(y.checked_sub(oy)?).ok()?,
            );
            let at = CellCoord::new(lx, ly)?;
            (cells.get(at).terrain == tektomancer_core::TerrainKind::Land).then_some((
                ly,
                lx,
                PanKind::from_u8(k).unwrap_or(PanKind::Mudflat),
            ))
        })
        .collect();
    local.sort_unstable();
    for (y, x, kind) in local {
        match runs.last_mut() {
            Some(r) if r.y == y && r.kind == kind && r.x0 + r.len == x => r.len += 1,
            _ => runs.push(PanRun {
                y,
                x0: x,
                len: 1,
                kind,
            }),
        }
    }
    runs
}

/// Gives every unclassified fragment the origin found for its basin in any
/// area, and every fragment of an arid terminal lake that origin.
pub fn resolve_origins(
    water: &mut AreaWater,
    objects_lakes: &[BasinId],
    origins: &BTreeMap<BasinId, LakeOrigin>,
) {
    for (form, id) in water.lakes.iter_mut().zip(objects_lakes) {
        match origins.get(id) {
            Some(&o) if form.origin == LakeOrigin::Unclassified => form.origin = o,
            // Every fragment of an arid terminal lake is one (recipe 7).
            Some(&LakeOrigin::AridTerminal) => form.origin = LakeOrigin::AridTerminal,
            _ => {}
        }
    }
}

/// Fine lattice spacing, micrometres (logic/02 §fine-formation).
const FINE_UM: i64 = crate::formation::FINE_SPACING_UM;

/// Recipe 9 (review 3.2-14): the formed thalweg of every river cell of an
/// area: the lowest fine-lattice node within the cell's 100 m footprint,
/// read through `node(x_um, y_um)` (the fine height of the node at that
/// position). Sorted by `(y, x)`, one per cell; cells whose nodes cannot
/// be read are skipped.
pub fn thalwegs(
    area: AreaCoord,
    objects: &AreaObjects,
    node: &mut dyn FnMut(i64, i64) -> Option<i32>,
) -> Vec<Thalweg> {
    let mut cells: Vec<CellCoord> = objects
        .rivers
        .iter()
        .flat_map(|r| r.course.iter().copied())
        .collect();
    cells.sort_unstable_by_key(|c| (c.y(), c.x()));
    cells.dedup();
    let (ox, oy) = (i64::from(area.x) * 512, i64::from(area.y) * 512);
    let half = CELL_UM / 2;
    let span = |c: i64| (c - half).div_euclid(FINE_UM) + 1..=(c + half).div_euclid(FINE_UM);
    cells
        .into_iter()
        .filter_map(|c| {
            let (cx, cy) = (
                (i64::from(c.x()) + ox) * CELL_UM,
                (i64::from(c.y()) + oy) * CELL_UM,
            );
            let mut best: Option<(i32, i64, i64)> = None;
            for ny in span(cy) {
                for nx in span(cx) {
                    let (x, y) = (nx * FINE_UM, ny * FINE_UM);
                    if x < 0 || y < 0 {
                        continue;
                    }
                    if let Some(z) = node(x, y) {
                        if best.is_none_or(|(b, _, _)| z < b) {
                            best = Some((z, x - cx, y - cy));
                        }
                    }
                }
            }
            let (bed_mm, dx, dy) = best?;
            Some(Thalweg {
                cell: c,
                dx_dm: i16::try_from(dx / 100_000).ok()?,
                dy_dm: i16::try_from(dy / 100_000).ok()?,
                bed_mm,
            })
        })
        .collect()
}
