//! Which rooms are joined, the corridors between them, and the doors and
//! arches where a corridor enters a room.

use super::zone_of;
use crate::grid::{edge_between, EdgeKey, Grid, Opening, CORRIDOR, FIRST_ROOM, ROCK};
use crate::rng::Rng;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use tektomancer_tactical::layout::{EdgeAxis, TAG_LOCKED, TAG_SECRET};
use tektomancer_tactical::WallRole;

/// A passage between rooms `a` and `b`.
#[derive(Debug, Clone, Copy)]
pub(super) struct Link {
    pub(super) a: usize,
    pub(super) b: usize,
    /// Closes a loop: the rooms are joined without it.
    spare: bool,
}

pub(super) fn dist(a: (u32, u32), b: (u32, u32)) -> u32 {
    a.0.abs_diff(b.0) + a.1.abs_diff(b.1)
}

/// Prim's minimum spanning tree over room centres: `(a, b)` pairs.
fn mst(centres: &[(u32, u32)]) -> Vec<(usize, usize)> {
    let n = centres.len();
    let mut inside = vec![false; n];
    let mut out = Vec::new();
    if n == 0 {
        return out;
    }
    inside[0] = true;
    for _ in 1..n {
        let nearest = (0..n)
            .filter(|&a| inside[a])
            .flat_map(|a| (0..n).map(move |b| (a, b)))
            .filter(|&(_, b)| !inside[b])
            .min_by_key(|&(a, b)| dist(centres[a], centres[b]));
        if let Some((a, b)) = nearest {
            inside[b] = true;
            out.push((a, b));
        }
    }
    out
}

/// The passages: the spanning tree, plus a few short ones that close loops.
pub(super) fn links(rng: &mut Rng, centres: &[(u32, u32)]) -> Vec<Link> {
    let n = centres.len();
    let tree = mst(centres);
    let length = |a: usize, b: usize| dist(centres[a], centres[b]);
    let longest = tree.iter().map(|&(a, b)| length(a, b)).max().unwrap_or(0);
    let mut extra: Vec<(u32, usize, usize)> = (0..n)
        .flat_map(|a| (a + 1..n).map(move |b| (a, b)))
        .filter(|&(a, b)| !tree.contains(&(a, b)) && !tree.contains(&(b, a)))
        .map(|(a, b)| (length(a, b), a, b))
        .filter(|&(d, _, _)| d <= longest + longest / 3)
        .collect();
    extra.sort_unstable();
    let mut links: Vec<Link> = tree
        .iter()
        .map(|&(a, b)| Link { a, b, spare: false })
        .collect();
    let most = links.len() + (n / 4).max(1);
    for (_, a, b) in extra.into_iter().take((n / 4).max(1) * 2) {
        if links.len() < most && rng.chance(0.6) {
            links.push(Link { a, b, spare: true });
        }
    }
    links
}

/// `v` one step nearer `to`.
fn toward(v: u32, to: u32) -> u32 {
    match v.cmp(&to) {
        Ordering::Less => v + 1,
        Ordering::Equal => v,
        Ordering::Greater => v - 1,
    }
}

/// An L-shaped path of squares from `a` to `b`.
fn l_path(rng: &mut Rng, a: (u32, u32), b: (u32, u32)) -> Vec<(u32, u32)> {
    let corner = if rng.chance(0.5) {
        (b.0, a.1)
    } else {
        (a.0, b.1)
    };
    let mut out = vec![a];
    let mut at = a;
    for end in [corner, b] {
        while at != end {
            at = (toward(at.0, end.0), toward(at.1, end.1));
            out.push(at);
        }
    }
    out
}

/// An edge where a passage changes zone.
pub(super) struct Entry {
    /// The rooms it enters.
    rooms: BTreeSet<u32>,
    /// Only loop passages use it.
    spare: bool,
    /// The squares on either side.
    pub(super) squares: [(u32, u32); 2],
}

/// Entries by edge.
pub(super) type Entries = BTreeMap<EdgeKey, Entry>;

/// Carves every passage into `g`, then reads the zone changes along each.
pub(super) fn carve(
    rng: &mut Rng,
    g: &mut Grid,
    centres: &[(u32, u32)],
    links: &[Link],
) -> Entries {
    let paths: Vec<(Vec<(u32, u32)>, bool)> = links
        .iter()
        .map(|l| (l_path(rng, centres[l.a], centres[l.b]), l.spare))
        .collect();
    for &(x, y) in paths.iter().flat_map(|(path, _)| path) {
        if g.at(x, y) == ROCK {
            g.set(x, y, CORRIDOR);
        }
    }
    let mut entries = Entries::new();
    for (path, spare) in &paths {
        for (&a, &b) in path.iter().zip(&path[1..]) {
            let zones = [g.at(a.0, a.1), g.at(b.0, b.1)];
            if zones[0] == zones[1] {
                continue;
            }
            let entry = entries.entry(edge_between(a, b)).or_insert_with(|| Entry {
                rooms: BTreeSet::new(),
                spare: true,
                squares: [a, b],
            });
            entry
                .rooms
                .extend(zones.into_iter().filter(|&z| z >= FIRST_ROOM));
            entry.spare &= spare;
        }
    }
    entries
}

/// What stands in each entry: treasure doors are locked, loop doors
/// sometimes secret, and there are some arches and some locked doors.
pub(super) fn openings(
    rng: &mut Rng,
    entries: &Entries,
    treasure: Option<usize>,
) -> BTreeMap<EdgeKey, Opening> {
    let door =
        |tags: &[&str]| Opening::Door(WallRole::Door, tags.iter().map(|&t| t.to_owned()).collect());
    let treasure = treasure.map(zone_of);
    let mut openings: BTreeMap<EdgeKey, Opening> = entries
        .iter()
        .map(|(edge, e)| {
            let opening = if treasure.is_some_and(|z| e.rooms.contains(&z)) {
                door(&[TAG_LOCKED])
            } else if e.spare && rng.chance(0.4) {
                door(&[TAG_SECRET])
            } else if rng.chance(0.2) {
                Opening::Arch
            } else if rng.chance(0.15) {
                door(&[TAG_LOCKED])
            } else {
                door(&[])
            };
            (*edge, opening)
        })
        .collect();
    // An arch beside another opening would leave the neighbour's door with
    // a free end; such arches get a plain door instead.
    let crowded: Vec<EdgeKey> = openings
        .iter()
        .filter(|(_, o)| **o == Opening::Arch)
        .map(|(e, _)| *e)
        .filter(|&(axis, x, y)| {
            let beside = match axis {
                EdgeAxis::Horizontal => [(axis, x.wrapping_sub(1), y), (axis, x + 1, y)],
                EdgeAxis::Vertical => [(axis, x, y.wrapping_sub(1)), (axis, x, y + 1)],
            };
            beside.iter().any(|e| openings.contains_key(e))
        })
        .collect();
    for e in crowded {
        openings.insert(e, door(&[]));
    }
    openings
}

/// Passages between each of the `n` rooms and `from`.
pub(super) fn hops(n: usize, links: &[Link], from: usize) -> Vec<u32> {
    let mut d = vec![u32::MAX; n];
    let mut queue = VecDeque::from([from]);
    if from < n {
        d[from] = 0;
    }
    while let Some(here) = queue.pop_front() {
        for l in links {
            let next = if l.a == here {
                l.b
            } else if l.b == here {
                l.a
            } else {
                continue;
            };
            if d[next] == u32::MAX {
                d[next] = d[here] + 1;
                queue.push_back(next);
            }
        }
    }
    d
}
