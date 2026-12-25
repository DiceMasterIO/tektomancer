//! Wall-kit assembly (goal 62): edge pieces on square edges, joint pieces on
//! grid vertices chosen from each vertex's four-arm connectivity mask.
//!
//! Interior partitions (edges tagged `partition`) are drawn thin. A vertex
//! where a partition meets an exterior or party wall takes its joint from
//! the exterior arms alone, so the heavy shell runs on unbroken and the
//! partition only abuts it; a vertex with partition arms only takes a thin
//! joint. Natural rock faces (edges tagged `natural`) are drawn as
//! smoothed outlines by `super::natural` instead.

use super::sprites::{Pose, Sprites, Thin};
use super::stamp::Op;
use crate::catalog::{Asset, WallRole};
use crate::layout::{EdgeAxis, TacticalLayout, WallSegment};
use crate::library::Library;
use crate::noise::hash2;
use std::collections::BTreeMap;

/// Arm directions in mask order.
pub const NORTH: usize = 0;
/// East arm.
pub const EAST: usize = 1;
/// South arm.
pub const SOUTH: usize = 2;
/// West arm.
pub const WEST: usize = 3;

/// Canonical arms of each joint role, `[n, e, s, w]`, matching
/// [`WallRole`]'s documentation and the art convention in the README.
#[must_use]
pub fn canonical_arms(role: WallRole) -> [bool; 4] {
    match role {
        WallRole::Corner => [false, true, true, false],
        WallRole::Tee => [false, true, true, true],
        WallRole::Cross => [true; 4],
        WallRole::End => [false, true, false, false],
        WallRole::Post => [false, true, false, true],
        _ => [false; 4],
    }
}

/// Rotates an arm mask clockwise by one quarter turn: north becomes east.
#[must_use]
pub fn rotate_cw(m: [bool; 4]) -> [bool; 4] {
    [m[WEST], m[NORTH], m[EAST], m[SOUTH]]
}

/// Chooses the joint piece and its clockwise quarter turns for an arm mask.
/// Two opposite arms give a `Post`; no arms give `None`.
#[must_use]
pub fn select_joint(arms: [bool; 4]) -> Option<(WallRole, u8)> {
    let role = match arms.iter().filter(|a| **a).count() {
        0 => return None,
        1 => WallRole::End,
        2 if arms[NORTH] == arms[SOUTH] => WallRole::Post,
        2 => WallRole::Corner,
        3 => WallRole::Tee,
        _ => WallRole::Cross,
    };
    let mut m = canonical_arms(role);
    for turns in 0..4 {
        if m == arms {
            return Some((role, turns));
        }
        m = rotate_cw(m);
    }
    None
}

/// An edge piece to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeDraw<'a> {
    /// The segment.
    pub segment: &'a WallSegment,
    /// Centre in squares ×2 (half-square units keep it integral).
    pub centre2: (u32, u32),
    /// Quarter turns: 0 for horizontal edges, 1 for vertical.
    pub turns: u8,
}

/// A joint piece to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JointDraw<'a> {
    /// Vertex in squares.
    pub vertex: (u32, u32),
    /// Kit of the first arm found in N, E, S, W order.
    pub kit: &'a str,
    /// The chosen role.
    pub role: WallRole,
    /// Clockwise quarter turns.
    pub turns: u8,
    /// Every arm is an interior partition: draw the thin joint.
    pub thin: bool,
}

/// The segment drawn on each edge: later segments on the same edge
/// replace earlier ones (a door punched into a run).
fn by_edge(layout: &TacticalLayout) -> BTreeMap<(EdgeAxis, u32, u32), &WallSegment> {
    let mut edges = BTreeMap::new();
    for w in &layout.walls {
        edges.insert((w.axis, w.x, w.y), w);
    }
    edges
}

/// The edges drawn as natural outlines (`super::natural`), not as kit
/// pieces.
#[must_use]
pub fn natural_edges(layout: &TacticalLayout) -> BTreeMap<(EdgeAxis, u32, u32), &WallSegment> {
    let mut edges = by_edge(layout);
    edges.retain(|_, w| super::natural::is_natural(w));
    edges
}

/// Every edge and joint piece of a layout, in draw order. Natural edges
/// are left to `super::natural` and are no joint's arms.
#[must_use]
pub fn assemble(layout: &TacticalLayout) -> (Vec<EdgeDraw<'_>>, Vec<JointDraw<'_>>) {
    let mut edges = by_edge(layout);
    edges.retain(|_, w| !super::natural::is_natural(w));
    let edge_draws = edges
        .values()
        .map(|w| match w.axis {
            EdgeAxis::Horizontal => EdgeDraw {
                segment: w,
                centre2: (2 * w.x + 1, 2 * w.y),
                turns: 0,
            },
            EdgeAxis::Vertical => EdgeDraw {
                segment: w,
                centre2: (2 * w.x, 2 * w.y + 1),
                turns: 1,
            },
        })
        .collect();
    let mut joints = Vec::new();
    for vy in 0..=layout.height {
        for vx in 0..=layout.width {
            let arm = |axis, x: Option<u32>, y: Option<u32>| match (x, y) {
                (Some(x), Some(y)) => edges.get(&(axis, x, y)).copied(),
                _ => None,
            };
            let found = [
                arm(EdgeAxis::Vertical, Some(vx), vy.checked_sub(1)),
                arm(EdgeAxis::Horizontal, Some(vx), Some(vy)),
                arm(EdgeAxis::Vertical, Some(vx), Some(vy)),
                arm(EdgeAxis::Horizontal, vx.checked_sub(1), Some(vy)),
            ];
            let outer = found.map(|f| f.filter(|s| !s.is_partition()));
            let thin = outer.iter().all(Option::is_none);
            let arms = if thin { found } else { outer };
            let mask = arms.map(|f| f.is_some());
            let Some((role, turns)) = select_joint(mask) else {
                continue;
            };
            if let Some(seg) = arms.iter().flatten().next() {
                joints.push(JointDraw {
                    vertex: (vx, vy),
                    kit: &seg.kit,
                    role,
                    turns,
                    thin,
                });
            }
        }
    }
    (edge_draws, joints)
}

/// One of a kit role's pieces (its `.alt<N>` takes included), by a hash
/// of world coordinates `(a, b)` so neighbouring windows agree.
pub(super) fn pick<'a>(pieces: &[&'a Asset], seed: u64, a: i64, b: i64) -> Option<&'a Asset> {
    let n = pieces.len() as u64;
    let i = usize::try_from(hash2(seed ^ 0xA11, a, b) % n.max(1)).ok()?;
    pieces.get(i).copied()
}

/// The pieces of `kit` with `role`: for a partition, the dedicated
/// `<kit>_partition` pieces when the library has them, else the kit's own
/// pieces thinned by `fallback`.
fn kit_pieces<'a>(
    lib: &'a Library,
    kit: &str,
    role: WallRole,
    partition: bool,
    fallback: Thin,
) -> (Vec<&'a Asset>, Thin) {
    if partition {
        let own = lib.wall_pieces(&format!("{kit}_partition"), role);
        if !own.is_empty() {
            return (own, Thin::No);
        }
        return (lib.wall_pieces(kit, role), fallback);
    }
    (lib.wall_pieces(kit, role), Thin::No)
}

/// Queues edge pieces, then joints over their ends. Pieces are picked by
/// world edge midpoint (in half squares) and world vertex.
pub(super) fn draw(
    ops: &mut Vec<Op>,
    sprites: &mut Sprites<'_>,
    lib: &Library,
    seed: u64,
    layout: &TacticalLayout,
) {
    let (edges, joints) = assemble(layout);
    let p = i64::from(sprites.ppsq);
    let (ox, oy) = layout.world_origin();
    for e in &edges {
        let (pieces, thin) = kit_pieces(
            lib,
            &e.segment.kit,
            e.segment.drawn_role(),
            e.segment.is_partition(),
            Thin::Band,
        );
        let (wx, wy) = (
            2 * ox + i64::from(e.centre2.0),
            2 * oy + i64::from(e.centre2.1),
        );
        let Some(a) = pick(&pieces, seed, wx, wy) else {
            continue;
        };
        let (cx, cy) = (
            i64::from(e.centre2.0) * p / 2,
            i64::from(e.centre2.1) * p / 2,
        );
        sprites.push(
            ops,
            a,
            Pose {
                thin,
                ..Pose::turned(e.turns, false)
            },
            (cx - p / 2, cy - p / 2),
        );
    }
    for j in &joints {
        let (pieces, thin) = kit_pieces(lib, j.kit, j.role, j.thin, Thin::Joint);
        let (wx, wy) = (ox + i64::from(j.vertex.0), oy + i64::from(j.vertex.1));
        let Some(a) = pick(&pieces, seed, wx, wy) else {
            continue;
        };
        let (cx, cy) = (i64::from(j.vertex.0) * p, i64::from(j.vertex.1) * p);
        sprites.push(
            ops,
            a,
            Pose {
                thin,
                ..Pose::turned(j.turns, false)
            },
            (cx - p / 2, cy - p / 2),
        );
    }
}
