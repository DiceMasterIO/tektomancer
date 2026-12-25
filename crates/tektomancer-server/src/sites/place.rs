//! Where a world's sites lie (logic/18 §site-place): dungeons beside
//! settlements, caves at the foot of steep ground. A pure function of the
//! world seed, the cells and the settlements.

use super::SiteId;
use std::collections::BTreeSet;
use tektomancer_dungeon::Kind;
use tektomancer_ids::hash::subseed;
use tektomancer_ids::SettlementId;

/// Side of a cave tile, cells (3.2 km). Fixed: density moves
/// [`CAVE_ODDS`], never the grid, so a denser world keeps its caves.
pub const TILE: u32 = 32;
/// A tile's steepest cell must slope at least this.
pub const STEEP_MILLI_DEG: u16 = 15_000;
/// A cave's entrance cell must slope less than this.
pub const WALKABLE_MILLI_DEG: u16 = 15_000;
/// Share of qualifying tiles that keep their cave, per mille.
pub const CAVE_ODDS: u64 = 300;
/// Share of villages that get a dungeon, per mille.
pub const VILLAGE_ODDS: u64 = 100;
/// A dungeon's entrance lies this many cells from its settlement.
pub const RING: std::ops::RangeInclusive<u32> = 2..=16;
/// A town or city this near (cells) makes a site's base tier 1.
pub const NEAR_CELLS: i64 = 150;

/// What placement reads of one cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellFacts {
    /// Land, not sea or lake.
    pub land: bool,
    /// `Cell.slope_milli_deg`.
    pub slope_milli_deg: u16,
    /// Passes logic/18 §site-place "entrance cell": land with no
    /// watercourse, road, land use, owner or building.
    pub free: bool,
}

/// A settlement that may anchor a dungeon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seat {
    /// Settlement id.
    pub id: SettlementId,
    /// Its cell.
    pub cell: (u32, u32),
    /// Its tier.
    pub rank: SeatRank,
}

/// Settlement tiers that can anchor a dungeon (hamlets never do).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeatRank {
    /// One in ten gets a dungeon.
    Village,
    /// Always gets one.
    Town,
    /// Always gets one, at least two levels deep.
    City,
}

/// A site before its levels are fixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chosen {
    /// Dungeon or cave.
    pub kind: Kind,
    /// Entrance cell.
    pub cell: (u32, u32),
    /// The settlement a dungeon hangs on.
    pub settlement: Option<SettlementId>,
    /// Fewest levels it may have.
    pub min_levels: u32,
    /// Danger tier of level 1.
    pub base_tier: u8,
}

/// The site id: stable per kind and entrance cell.
#[must_use]
pub fn site_id(kind: Kind, gx: u32, gy: u32) -> SiteId {
    let k = u64::from(kind == Kind::Cave);
    SiteId(subseed(k, "arda-site id", &[u64::from(gx), u64::from(gy)]))
}

/// Every site of a `size` (cells wide, high) world, dungeons first, each
/// group in a fixed order.
#[must_use]
pub fn choose(
    seed: u64,
    size: (u32, u32),
    cell: &dyn Fn(u32, u32) -> CellFacts,
    seats: &[Seat],
) -> Vec<Chosen> {
    let inside = |x: u32, y: u32| x >= 1 && y >= 1 && x + 1 < size.0 && y + 1 < size.1;
    let base_tier = |(x, y): (u32, u32)| -> u8 {
        let near = seats.iter().any(|s| {
            let (dx, dy) = (
                i64::from(s.cell.0) - i64::from(x),
                i64::from(s.cell.1) - i64::from(y),
            );
            s.rank != SeatRank::Village && dx * dx + dy * dy <= NEAR_CELLS * NEAR_CELLS
        });
        if near {
            1
        } else {
            2
        }
    };
    let mut taken: BTreeSet<(u32, u32)> = BTreeSet::new();
    let mut out = Vec::new();
    for s in seats {
        let picked = s.rank != SeatRank::Village
            || subseed(seed, "arda-site village", &[s.id.get()]) % 1000 < VILLAGE_ODDS;
        if !picked {
            continue;
        }
        let reach = *RING.end();
        let (x0, y0) = (
            s.cell.0.saturating_sub(reach),
            s.cell.1.saturating_sub(reach),
        );
        let best = (y0..=s.cell.1 + reach)
            .flat_map(|y| (x0..=s.cell.0 + reach).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                RING.contains(&x.abs_diff(s.cell.0).max(y.abs_diff(s.cell.1)))
                    && inside(x, y)
                    && !taken.contains(&(x, y))
                    && cell(x, y).free
            })
            .min_by_key(|&(x, y)| {
                subseed(
                    seed,
                    "arda-site ring",
                    &[s.id.get(), u64::from(x), u64::from(y)],
                )
            });
        if let Some(at) = best {
            taken.insert(at);
            out.push(Chosen {
                kind: Kind::Dungeon,
                cell: at,
                settlement: Some(s.id),
                min_levels: if s.rank == SeatRank::City { 2 } else { 1 },
                base_tier: base_tier(at),
            });
        }
    }
    for ty in 0..size.1.div_ceil(TILE) {
        for tx in 0..size.0.div_ceil(TILE) {
            let steepest = (ty * TILE..((ty + 1) * TILE).min(size.1))
                .flat_map(|y| (tx * TILE..((tx + 1) * TILE).min(size.0)).map(move |x| (x, y)))
                .filter_map(|(x, y)| {
                    let c = cell(x, y);
                    c.land.then_some((c.slope_milli_deg, x, y))
                })
                // Steepest first; ties to the lowest (gy, gx).
                .min_by_key(|&(s, x, y)| (std::cmp::Reverse(s), y, x));
            let Some((slope, x, y)) = steepest else {
                continue;
            };
            if slope < STEEP_MILLI_DEG {
                continue;
            }
            let foot = [
                (x, y.wrapping_sub(1)),
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y + 1),
            ]
            .into_iter()
            .filter(|&(nx, ny)| nx < size.0 && ny < size.1 && inside(nx, ny))
            .filter(|at| !taken.contains(at))
            .filter_map(|(nx, ny)| {
                let c = cell(nx, ny);
                c.free.then_some((c.slope_milli_deg, ny, nx))
            })
            .min();
            let Some((foot_slope, fy, fx)) = foot else {
                continue;
            };
            let kept =
                subseed(seed, "arda-site cave", &[u64::from(tx), u64::from(ty)]) % 1000 < CAVE_ODDS;
            if foot_slope >= WALKABLE_MILLI_DEG || !kept {
                continue;
            }
            taken.insert((fx, fy));
            out.push(Chosen {
                kind: Kind::Cave,
                cell: (fx, fy),
                settlement: None,
                min_levels: 1,
                base_tier: base_tier((fx, fy)),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Free land, steep where `steep` says.
    fn land(steep: impl Fn(u32, u32) -> bool) -> impl Fn(u32, u32) -> CellFacts {
        move |x, y| CellFacts {
            land: true,
            slope_milli_deg: if steep(x, y) { 30_000 } else { 3_000 },
            free: true,
        }
    }

    fn seat(id: u64, cell: (u32, u32), rank: SeatRank) -> Seat {
        let id = SettlementId(id);
        Seat { id, cell, rank }
    }

    /// Towns and cities each get a dungeon in their ring, one village in ten
    /// does, and a city's has two levels at least.
    #[test]
    fn dungeons_lie_beside_settlements() {
        let towns = [
            seat(1, (100, 100), SeatRank::Town),
            seat(2, (300, 300), SeatRank::City),
        ];
        let flat = land(|_, _| false);
        let found = choose(42, (512, 512), &flat, &towns);
        assert_eq!(found.len(), 2);
        for (c, s) in found.iter().zip(&towns) {
            let away = c.cell.0.abs_diff(s.cell.0).max(c.cell.1.abs_diff(s.cell.1));
            assert!((2..=16).contains(&away), "{away} cells from {s:?}");
            let kind = (c.kind, c.settlement, c.base_tier);
            assert_eq!(kind, (Kind::Dungeon, Some(s.id), 1));
            assert_eq!(c.min_levels, if s.rank == SeatRank::City { 2 } else { 1 });
        }
        let at = |i: u32| (20 + i % 40 * 40, 20 + i / 40 * 40);
        let villages: Vec<_> = (0..2_000)
            .map(|i| seat(u64::from(i) + 1, at(i), SeatRank::Village))
            .collect();
        let found = choose(42, (2_048, 2_048), &flat, &villages);
        assert!((150..=250).contains(&found.len()), "{}", found.len());
        assert!(found.iter().all(|c| c.base_tier == 2));
    }

    /// A cave opens beside the steepest cell of some tiles, and is safer
    /// within 150 cells of a town.
    #[test]
    fn caves_open_at_the_foot_of_steep_ground() {
        let steep = land(|x, y| (x % 32, y % 32) == (10, 10));
        let town = [seat(1, (320, 320), SeatRank::Town)];
        let found = choose(42, (640, 640), &steep, &town);
        let caves: Vec<_> = found.iter().filter(|c| c.kind == Kind::Cave).collect();
        assert!((90..=150).contains(&caves.len()), "{} of 400", caves.len());
        for c in caves {
            let (x, y) = c.cell;
            assert_eq!((x % 32).abs_diff(10) + (y % 32).abs_diff(10), 1);
            let far = (x.abs_diff(320).pow(2) + y.abs_diff(320).pow(2)) > 150 * 150;
            assert_eq!((c.base_tier, c.min_levels), (if far { 2 } else { 1 }, 1));
        }
    }

    #[test]
    fn unfit_ground_holds_no_site() {
        let town = [seat(1, (100, 100), SeatRank::Town)];
        let (flat, cliff) = (land(|_, _| false), land(|_, _| true));
        let taken = |x, y| {
            let free = false;
            CellFacts {
                free,
                ..cliff(x, y)
            }
        };
        assert_eq!(choose(42, (640, 640), &taken, &town), []);
        assert_eq!(choose(42, (640, 640), &flat, &[]), []);
        // Nothing to walk on.
        assert_eq!(choose(42, (640, 640), &cliff, &[]), []);
    }
}
