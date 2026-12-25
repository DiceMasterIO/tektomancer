//! The tile vocabulary, block borders and the solver (logic/09 §wfc).

use crate::golden;
use tektomancer_refine::borders::{corner_star, solve_line, LineCorner, StarCorner};
use tektomancer_refine::classes::{Class, Mask, ALL, COUNT, LAND_MASK, PARTNERS};
use tektomancer_refine::tiles::{completable, dominant_land, tile_of, TILE_COUNT};
use tektomancer_refine::wfc::{solve, Problem, MAX_ATTEMPTS};
use Class::{Grass, Sand, Snow, Water};

/// A tile is fixed by the classes on its corners: 19 of one class, 72 pairs
/// of 14 patterns and 95 triples of 36, each with an id of its own.
#[test]
fn every_corner_pattern_has_its_tile() {
    let n = u32::try_from(COUNT).unwrap();
    let class = |i: u32, k: u32| ALL[(i / n.pow(k) % n) as usize];
    let patterns = (0..n.pow(4)).map(|i| [0, 1, 2, 3].map(|k| class(i, k)));
    let (mut ids, mut grounds) = (Vec::new(), Vec::new());
    for corners in patterns {
        ids.push(tile_of(corners).map(|t| t.0));
        grounds.push(dominant_land(corners).map(Class::rank));
    }
    let mut used: Vec<_> = ids.iter().flatten().copied().map(usize::from).collect();
    used.sort_unstable();
    assert!(used.into_iter().eq(0..TILE_COUNT));
    assert_eq!(TILE_COUNT, 19 + 72 * 14 + 95 * 36);
    let pin = |name: &str, v| (name.to_owned(), serde_json::to_vec(&v).unwrap());
    let ids: Vec<Option<u32>> = ids.into_iter().map(|id| id.map(u32::from)).collect();
    let grounds = grounds.into_iter().map(|g| g.map(u32::from)).collect();
    let keys = serde_json::to_vec(&ALL.map(Class::ground_key)).unwrap();
    let keys = ("keys".to_owned(), keys);
    golden::check("tiles", [pin("ids", ids), pin("grounds", grounds), keys]);
}

/// Costs that favour one class.
fn favour(cheap: Class) -> [f64; COUNT] {
    let mut cost = [5.0; COUNT];
    cost[cheap.index()] = 0.0;
    cost
}

fn line_corner(mask: Mask, cheap: Class) -> LineCorner {
    LineCorner {
        mask,
        side_a: LAND_MASK,
        side_b: LAND_MASK,
        cost: favour(cheap),
    }
}

/// Whether consecutive corners may share a tile with some inner corner.
fn tiles_along(line: &[LineCorner], classes: &[Class]) -> bool {
    let steps = classes.windows(2).zip(line);
    steps.fold(true, |ok, (step, corner)| {
        let used = step[0].bit() | step[1].bit();
        let meet = PARTNERS[step[0].index()] & step[1].bit() != 0;
        ok && meet && completable(used, &[corner.side_b])
    })
}

/// A border is the cheapest legal sequence the squares on both sides can
/// still complete; a frame that let one inner corner need two classes failed
/// every retry (review 3.4-5).
#[test]
fn borders_leave_every_square_completable() {
    let open = LAND_MASK | Water.bit();
    let mut change = vec![line_corner(LAND_MASK, Grass); 5];
    change.extend([line_corner(LAND_MASK, Class::ForestFloor); 5]);
    let (classes, legal) = solve_line(&change, Grass, Class::ForestFloor);
    assert!(legal && classes[..5] == [Grass; 5] && classes[5..] == [Class::ForestFloor; 5]);
    // Beside corner 2 only snow or water fits, which corner 3 would like.
    let mut narrow = vec![line_corner(open, Grass); 5];
    narrow[2].side_b = Snow.bit() | Water.bit();
    narrow[3].cost[Water.index()] = -10.0;
    let (classes, legal) = solve_line(&narrow, Grass, Grass);
    assert!(legal && tiles_along(&narrow[1..], &classes), "{classes:?}");
    // Snow may not meet water: the masks bend, so the border still tiles.
    let frozen = vec![line_corner(Snow.bit(), Snow); 4];
    let (classes, legal) = solve_line(&frozen, Water, Water);
    assert!(legal && tiles_along(&frozen, &classes), "{classes:?}");
    // Nothing fits beside the border at all: the best classes, flagged.
    let mut hopeless = vec![line_corner(LAND_MASK, Sand); 4];
    hopeless[1].side_a = 0;
    let best = (vec![Grass, Sand, Sand, Snow], false);
    assert_eq!(solve_line(&hopeless, Grass, Snow), best);
}

/// The corner four blocks share is solved with the first step along each
/// edge, so all four squares around it can be completed.
#[test]
fn block_corners_leave_every_square_completable() {
    let corner = |mask, cheap| StarCorner {
        mask,
        cost: favour(cheap),
    };
    let open = LAND_MASK | Water.bit();
    let arms = [
        corner(LAND_MASK, Grass),
        corner(open, Water),
        corner(LAND_MASK, Snow),
        corner(LAND_MASK, Grass),
    ];
    let star = corner_star(corner(open, Grass), arms, [LAND_MASK; 4]);
    for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0)] {
        let used = star.centre.bit() | star.arms[a].bit() | star.arms[b].bit();
        assert!(completable(used, &[LAND_MASK]), "{star:?}");
    }
    let frozen = [Snow; 4].map(|c| corner(c.bit(), c));
    let none = corner_star(corner(Water.bit(), Water), frozen, [LAND_MASK; 4]);
    assert_eq!((none.centre, none.arms), (Water, [Snow; 4]));
}

fn problem(n: usize, seed: u64, weight: impl Fn(usize, usize) -> f32) -> Problem {
    let weights = |i: usize| std::array::from_fn(|c| weight(i, c));
    Problem {
        n,
        masks: vec![LAND_MASK; n * n],
        weights: (0..n * n).map(weights).collect(),
        seed,
        key: (3, 4),
    }
}

/// Fixed corners no tile can join end in the relaxed fill: they are kept, the
/// others take their best class, and the squares that fail are named.
#[test]
fn a_contradiction_is_relaxed_and_named() {
    let grass = |_, c| if c == Grass.index() { 2.0 } else { 1.0 };
    let mut p = problem(4, 1, grass);
    (p.masks[0], p.masks[1]) = (Snow.bit(), Water.bit());
    let s = solve(&p);
    let mut classes = vec![Grass; 16];
    classes[..2].copy_from_slice(&[Snow, Water]);
    assert_eq!((s.classes, s.illegal), (classes, vec![0]));
    assert_eq!((s.relaxed, s.attempts), (true, MAX_ATTEMPTS));
}

/// Lattices whose corners want classes that rarely meet still solve.
#[test]
fn unruly_lattices_solve() {
    let cases = (0..4).map(|seed| {
        let wish = |i: usize| 1 + (i * 7 + usize::try_from(seed).unwrap()) % (COUNT - 1);
        let weight = |i, c| if c == wish(i) { 3.0 } else { 0.05 };
        let s = solve(&problem(65, seed, weight));
        assert!(!s.relaxed && s.illegal.is_empty());
        let mut bytes: Vec<u8> = s.classes.iter().map(|&c| c as u8).collect();
        bytes.extend(s.repairs.to_le_bytes());
        (format!("seed {seed}"), bytes)
    });
    golden::check("lattices", cases);
}
