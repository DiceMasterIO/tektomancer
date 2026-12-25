//! The wall edges of a block and which building's piece holds each.

use crate::plan::grid::SquareRect;
use std::collections::BTreeMap;
use tektomancer_tactical::catalog::WallRole;
use tektomancer_tactical::layout::EdgeAxis;

/// A block's wall edges: the piece, its kit, the owning building (0 the
/// curtain or a street edge) and what the edge is to the buildings.
pub(super) type Walls = BTreeMap<(i64, i64, EdgeAxis), (WallRole, &'static str, u64, WallClass)>;

fn priority(r: WallRole) -> u8 {
    match r {
        WallRole::Door | WallRole::Gate => 3,
        WallRole::Run => 2,
        _ => 1,
    }
}

/// What a wall edge is to the buildings beside it (logic/10
/// §party-walls).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallClass {
    /// Not a building's wall: the curtain, a fence, a hedge.
    Other,
    /// A building's outer wall with no building on the far side.
    Shell,
    /// An interior partition inside one building (tag `partition`).
    Partition,
    /// An outer wall two buildings share (tag `party`).
    Party,
}

impl WallClass {
    /// The edge's free tags.
    #[must_use]
    pub fn tags(self) -> Vec<String> {
        match self {
            Self::Partition => vec![tektomancer_tactical::layout::TAG_PARTITION.to_string()],
            Self::Party => vec![tektomancer_tactical::layout::TAG_PARTY.to_string()],
            Self::Other | Self::Shell => Vec::new(),
        }
    }
}

/// Whether edge `(x, y, axis)` lies on the boundary of `r`.
#[must_use]
pub const fn on_boundary(r: &SquareRect, (x, y, axis): (i64, i64, EdgeAxis)) -> bool {
    match axis {
        EdgeAxis::Horizontal => (y == r.y0 || y == r.y1) && x >= r.x0 && x < r.x1,
        EdgeAxis::Vertical => (x == r.x0 || x == r.x1) && y >= r.y0 && y < r.y1,
    }
}

/// Lays building `owner`'s piece on edge `k` of the block.
///
/// Shared party walls: the stronger piece wins, regardless of which building
/// was visited first (doors over runs over windows). The curtain wall
/// (owner 0) always wins. An outer wall another building also claims is a
/// party wall, whichever piece wins.
pub(super) fn claim(
    walls: &mut Walls,
    owner: u64,
    rect: &SquareRect,
    k: (i64, i64, EdgeAxis),
    (role, kit): (WallRole, &'static str),
) {
    let class = if on_boundary(rect, k) {
        WallClass::Shell
    } else {
        WallClass::Partition
    };
    let prior = walls.get(&k).copied();
    let party = class == WallClass::Shell
        && prior.is_some_and(|(_, _, other, c)| {
            other != 0 && other != owner && matches!(c, WallClass::Shell | WallClass::Party)
        });
    let class = if party { WallClass::Party } else { class };
    let keep = prior.is_some_and(|(r, _, other, _)| {
        other == 0 || (other != owner && (priority(r), other) >= (priority(role), owner))
    });
    if keep {
        if let (true, Some(w)) = (party, walls.get_mut(&k)) {
            w.3 = WallClass::Party;
        }
    } else {
        walls.insert(k, (role, kit, owner, class));
    }
}
