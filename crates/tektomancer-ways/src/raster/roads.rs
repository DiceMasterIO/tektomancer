//! Road bands: surface, verge, ditch and graded shoulder per class; then
//! retaining walls, milestones, junction signposts and bank reeds.

use super::{Band, Cell, Grid};
use crate::input::{m_to_ft, RoadClass, Terrain, SQUARE_M};
use crate::plan::{square_centre, Plan, WayPlan};
use crate::sidecar::{EdgeRole, Feature};
use tektomancer_ids::plane::{cross, sub, unit};
use tektomancer_tactical::layout::EdgeAxis;
use tektomancer_tactical::WallRole;

/// Milestone spacing along highways and roads, metres.
pub const MILESTONE_M: f64 = 1000.0;
/// A drop of at least this many feet off a road edge gets a retaining wall.
pub const RETAIN_FT: i16 = 4;

/// Surface ground for a class and wealth (`h` is a per-square hash).
fn surface(way: &WayPlan, h: f64, edge: bool) -> &'static str {
    match way.class {
        RoadClass::Highway if way.wealth >= 96 => {
            if edge && h < 0.22 {
                "gravel"
            } else {
                "cobbles"
            }
        }
        RoadClass::Highway => "gravel",
        RoadClass::Road if way.wealth >= 170 => "cobbles",
        RoadClass::Road if way.wealth >= 60 => {
            if edge && h < 0.3 {
                "dirt"
            } else {
                "gravel"
            }
        }
        RoadClass::Road | RoadClass::Track | RoadClass::Footpath | RoadClass::None => {
            if way.wealth < 60 && h < 0.18 {
                "mud"
            } else {
                "dirt"
            }
        }
    }
}

/// Takes a square for a way's band, unless it is water or a stronger claim
/// holds it.
fn claim(c: &mut Cell, band: Band, class: RoadClass) -> bool {
    let claim = Some((band, class.rank()));
    if c.water || claim <= c.claim {
        return false;
    }
    c.claim = claim;
    // A band that takes a square over replaces what the lower band left:
    // a ditch's pool or a cut face's difficulty must not survive under a
    // crossing highway's surface.
    c.difficult = false;
    c.water_ft = None;
    true
}

/// How far each band of a way reaches from its centreline, in squares.
struct Section {
    surface: f64,
    verge: f64,
    ditch: f64,
    shoulder: f64,
}

impl Section {
    fn of(way: &WayPlan) -> Self {
        let surface = f64::from(way.spec.width_sq) / 2.0;
        let verge = surface + way.spec.verge_sq;
        let ditch = verge + if way.spec.ditches { 1.0 } else { 0.0 };
        Self {
            surface,
            verge,
            ditch,
            shoulder: ditch + 2.0,
        }
    }

    /// The band `side` squares right of the centreline (left when negative).
    fn band(&self, side: f64) -> Band {
        let d = side.abs();
        // Half-open (-W/2, W/2]: exactly W squares across a straight road.
        if side > -self.surface && side <= self.surface {
            Band::Surface
        } else if d <= self.verge {
            Band::Verge
        } else if d <= self.ditch {
            Band::Ditch
        } else {
            Band::Shoulder
        }
    }
}

/// Paints every way, lowest class first so higher classes win overlaps.
pub fn paint(g: &mut Grid, plan: &Plan, terrain: &dyn Terrain) {
    let mut ways: Vec<&WayPlan> = plan.ways.iter().collect();
    ways.sort_by_key(|w| (w.class.rank(), w.road_id, w.segment));
    let squares: Vec<(i64, i64)> = g.squares().collect();
    for way in ways {
        let section = Section::of(way);
        for &(gx, gy) in &squares {
            let p = square_centre(gx, gy);
            let Some(hit) = way.dense.nearest(p, section.shoulder * SQUARE_M) else {
                continue;
            };
            let side = hit.side / SQUARE_M;
            let d = side.abs();
            let band = section.band(side);
            let road_ft = m_to_ft(hit.z);
            // Draws of the square itself, and of the stretch of way beside
            // it: ruts and pools run on along the road.
            let h = g.hash(0x5EF, gx, gy);
            #[allow(clippy::cast_possible_truncation)] // bounded stretch index
            let along = |salt: u64, stretch_m: f64| {
                let stretch = (hit.s / stretch_m).floor() as i64;
                g.hash(salt, stretch, i64::from(side > 0.0))
            };
            let rut = along(0x12F7, 4.0) < 0.3;
            // Ditches hold standing water only on wet ground.
            let pool =
                band == Band::Ditch && along(0xD17C, 3.0) < 0.2 && terrain.wet_ground(gx, gy);
            let near_river = || {
                plan.channels
                    .iter()
                    .any(|ch| ch.dist(p, ch.width_m / 2.0 + 4.0 * SQUARE_M).is_some())
            };
            let Some(c) = g.get_mut(gx, gy) else { continue };
            if !claim(c, band, way.class) {
                continue;
            }
            if band != Band::Shoulder {
                c.class = Some(way.class);
                c.elev_ft = Some(road_ft);
            }
            match band {
                Band::Surface => {
                    let muddy = match way.class {
                        RoadClass::Track => rut || near_river(),
                        RoadClass::Footpath => near_river(),
                        _ => false,
                    };
                    c.ground = Some(if muddy {
                        "mud"
                    } else {
                        surface(way, h, d > section.surface - 1.0)
                    });
                    c.feature = if way.class == RoadClass::Track {
                        Feature::Ruts
                    } else {
                        Feature::Road
                    };
                }
                Band::Verge => {
                    c.ground = (h < 0.35).then_some("dirt");
                    c.feature = Feature::Verge;
                }
                Band::Ditch => {
                    c.ground = Some("mud");
                    c.feature = Feature::Ditch;
                    c.elev_ft = Some(road_ft - 1);
                    c.water_ft = pool.then_some(1);
                    c.difficult = true;
                }
                Band::Shoulder => {
                    let f = ((d - section.ditch) / 2.0).clamp(0.0, 1.0);
                    let e = f64::from(road_ft) + (f64::from(c.terrain_ft) - f64::from(road_ft)) * f;
                    c.elev_ft = Some(m_to_ft(e * 0.3048));
                    if c.terrain_ft - road_ft >= RETAIN_FT {
                        c.ground = Some("scree");
                        c.feature = Feature::CutFace;
                        c.difficult = true;
                    } else {
                        c.feature = Feature::Shoulder;
                    }
                }
            }
        }
    }
}

fn is_way(f: Feature) -> bool {
    matches!(
        f,
        Feature::Road | Feature::Ruts | Feature::Verge | Feature::Abutment | Feature::Bridge
    )
}

/// Retaining walls, milestones, signposts and reeds.
pub fn finish(g: &mut Grid, plan: &Plan) {
    retaining_walls(g);
    milestones(g, plan);
    signposts(g, plan);
    reeds(g);
}

fn retaining_walls(g: &mut Grid) {
    let mut walls = Vec::new();
    for (gx, gy) in g.squares() {
        let Some(c) = g.get(gx, gy) else { continue };
        if !matches!(c.feature, Feature::Road | Feature::Ruts | Feature::Verge) {
            continue;
        }
        let e = c.elevation();
        // (neighbour, edge square, axis): the edge between the two squares.
        for (nx, ny, ex, ey, axis) in [
            (gx + 1, gy, gx + 1, gy, EdgeAxis::Vertical),
            (gx - 1, gy, gx, gy, EdgeAxis::Vertical),
            (gx, gy + 1, gx, gy + 1, EdgeAxis::Horizontal),
            (gx, gy - 1, gx, gy, EdgeAxis::Horizontal),
        ] {
            let Some(n) = g.get(nx, ny) else { continue };
            if is_way(n.feature) || n.water || n.feature == Feature::Building {
                continue;
            }
            if e - n.elevation() >= RETAIN_FT {
                walls.push((ex, ey, axis));
            }
        }
    }
    for (x, y, axis) in walls {
        g.wall(x, y, axis, WallRole::Run, "drystone", EdgeRole::Retaining);
    }
}

fn milestones(g: &mut Grid, plan: &Plan) {
    for way in plan
        .ways
        .iter()
        .filter(|w| w.class.rank() >= RoadClass::Road.rank())
    {
        let off = (f64::from(way.spec.width_sq) / 2.0 + way.spec.verge_sq * 0.5 + 0.5) * SQUARE_M;
        for run in &way.dense.runs {
            for w in run.windows(2) {
                let k = (w[1].s / MILESTONE_M).floor();
                if k < 1.0 || (w[0].s / MILESTONE_M).floor() == k {
                    continue;
                }
                let dir = unit(sub(w[1].p, w[0].p));
                let p = [w[1].p[0] - dir[1] * off, w[1].p[1] + dir[0] * off];
                g.prop(p[0] / SQUARE_M, p[1] / SQUARE_M, "prop.milestone", 0);
            }
        }
    }
}

fn signposts(g: &mut Grid, plan: &Plan) {
    for j in &plan.junctions {
        let main = &plan.ways[j.main];
        let Some(hit) = main.dense.nearest(j.at, 5.0) else {
            continue;
        };
        let d = hit.dir;
        let right = cross(d, j.branch_dir) > 0.0;
        // Opposite the branch, beyond the main road's verge.
        let off = (f64::from(main.spec.width_sq) / 2.0 + main.spec.verge_sq + 0.5) * SQUARE_M;
        let s = if right { -1.0 } else { 1.0 };
        let p = [j.at[0] - d[1] * off * s, j.at[1] + d[0] * off * s];
        g.prop(p[0] / SQUARE_M, p[1] / SQUARE_M, "prop.signpost", 0);
    }
}

#[allow(clippy::cast_precision_loss)] // small grid indices
fn reeds(g: &mut Grid) {
    let mut add = Vec::new();
    for (gx, gy) in g.squares() {
        let Some(c) = g.get(gx, gy) else { continue };
        if c.feature == Feature::Bank && g.hash(0x2EED, gx, gy) < 0.12 {
            add.push((gx as f64 + 0.5, gy as f64 + 0.5));
        }
    }
    for (x, y) in add {
        g.prop(x, y, "veg.reeds", 0);
    }
}
