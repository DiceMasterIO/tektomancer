//! The solver over a few tile sets: pinned grids, legality, limits,
//! contradictions and the work lists `tektomancer-refine` shares.
#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

#[path = "../../../tests/support/golden.rs"]
mod golden;

use tektomancer_wfc::frontier::{Frontier, WorkQueue};
use tektomancer_wfc::hash::Stream;
use tektomancer_wfc::{
    solve, violations, Anchor, Dir, Failure, Limit, Problem, Rules, TileSet, WfcError, MAX_ATTEMPTS,
};

/// `tiles` tiles that may meet where `meets` says, across open floor (0).
/// A wall (1) lets any pair meet.
fn rules(tiles: usize, meets: impl Fn(usize, usize) -> bool) -> Rules {
    let mut r = Rules::new(tiles, 2).unwrap();
    for d in Dir::ALL {
        for a in 0..tiles {
            for b in a..tiles {
                if meets(a, b) {
                    r.allow(a, d, b, 0);
                }
                r.allow(a, d, b, 1);
            }
        }
    }
    r
}

/// Heights that step by at most one.
fn ladder() -> Rules {
    rules(5, |a, b| b - a <= 1)
}

fn open(r: &Rules, w: usize, h: usize, seed: u64) -> Problem<'_> {
    let domains = vec![TileSet::first_n(r.tiles()); w * h];
    let mut p = Problem::new(r, w, h, domains, vec![[0; 4]; w * h]);
    p.seed = seed;
    p.key = [1, -2, 3];
    p
}

/// Road (1) never touches shore (2); the corners are fixed, shore is wanted
/// three times and road is capped.
fn village(r: &Rules, seed: u64) -> Problem<'_> {
    let mut p = open(r, 12, 9, seed);
    p.domains[0] = TileSet::single(1);
    p.domains[107] = TileSet::single(2);
    p.weight = &|_, t| [5, 3, 1][t];
    p.anchors = vec![Anchor {
        options: (0..108).map(|i| (i, TileSet::single(2))).collect(),
        count: 3,
    }];
    p.limits = vec![Limit {
        tiles: TileSet::single(1),
        cells: Vec::new(),
        max: 10,
    }];
    p
}

#[test]
fn solved_grids_are_pinned() {
    let shore = rules(3, |a, b| (a, b) != (1, 2));
    let ladder = ladder();
    let mut walled = open(&ladder, 8, 8, 5);
    for i in 0..8 {
        walled.edges[i * 8 + 3][Dir::E.index()] = 1;
        walled.edges[i * 8 + 4][Dir::W.index()] = 1;
    }
    walled.domains[0] = TileSet::single(0);
    walled.domains[7] = TileSet::single(4);
    // Peaks and pits close together, so choices contradict and are repaired.
    let tight = |seed| {
        let mut p = open(&ladder, 16, 16, seed);
        p.anchors = [(0, 4), (4, 0), (0, 4), (4, 0)]
            .iter()
            .enumerate()
            .map(|(k, &(t, _))| Anchor {
                options: (k * 64..k * 64 + 64)
                    .map(|i| (i, TileSet::single(t)))
                    .collect(),
                count: 3,
            })
            .collect();
        p.limits = vec![Limit {
            tiles: TileSet::single(2),
            cells: (0..128).collect(),
            max: 6,
        }];
        p
    };
    let mut zero = open(&shore, 6, 6, 9);
    zero.weight = &|_, _| 0;
    let mut problems: Vec<(String, Problem<'_>)> =
        vec![("walled".into(), walled), ("zero weights".into(), zero)];
    for seed in [1, 2, 42] {
        problems.push((format!("village {seed}"), village(&shore, seed)));
        problems.push((format!("tight {seed}"), tight(seed)));
        problems.push((format!("ladder {seed}"), open(&ladder, 24, 24, seed)));
    }
    let cases = problems.into_iter().map(|(name, p)| {
        let got = solve(&p, MAX_ATTEMPTS, &|_| true);
        if let Ok(s) = &got {
            assert_eq!(violations(&p, &s.tiles), [], "{name}");
            for l in &p.limits {
                let scope = |i: &usize| l.cells.is_empty() || l.cells.contains(i);
                let used =
                    (0..s.tiles.len()).filter(|i| scope(i) && l.tiles.contains(s.tiles[*i].into()));
                assert!(used.count() <= l.max as usize, "{name}");
            }
            for a in &p.anchors {
                let held = (a.options.iter()).filter(|(i, t)| t.contains(s.tiles[*i].into()));
                assert!(held.count() >= a.count as usize, "{name}");
            }
        }
        (name, format!("{got:?}").into_bytes())
    });
    let mut s = Stream::new(1, 2, -3, 4);
    let draws = format!("{} {} {}", s.next_u64(), s.next_unit(), s.below(1000));
    let stream = ("stream".to_string(), draws.into_bytes());
    golden::check("solver", cases.chain([stream]));
}

#[test]
fn unsolvable_problems_fail_after_every_attempt() {
    let ladder = ladder();
    let mut banned = ladder.clone();
    banned.forbid_edge(4, Dir::N, 0);
    let fails = |break_it: &dyn Fn(&mut Problem<'_>), attempts, rejected, why: &str| {
        let mut p = open(&ladder, 4, 4, 1);
        break_it(&mut p);
        let got = solve(&p, 2, &|_| why != "check");
        assert_eq!(got, Err(Failure { attempts, rejected }), "{why}");
    };
    let limit = |max| Limit {
        tiles: TileSet::first_n(5),
        cells: Vec::new(),
        max,
    };
    let anchor = |count| Anchor {
        options: vec![(0, TileSet::single(1))],
        count,
    };
    let cliff = |p: &mut Problem<'_>| {
        (p.domains[0], p.domains[1]) = (TileSet::single(0), TileSet::single(4));
    };
    fails(&|_| (), 2, 2, "check");
    fails(&cliff, 2, 0, "neighbours");
    fails(&|p| p.limits = vec![limit(3)], 2, 0, "over the cap");
    fails(&|p| p.anchors = vec![anchor(2)], 2, 0, "too few options");
    fails(&|p| p.domains.truncate(15), 0, 0, "domains");
    fails(&|p| p.edges.truncate(15), 0, 0, "edges");
    let mut edged = open(&banned, 1, 1, 1);
    edged.domains[0] = TileSet::single(4);
    let got = solve(&edged, 2, &|_| true);
    let want = Failure {
        attempts: 2,
        rejected: 0,
    };
    assert_eq!(got, Err(want), "forbidden side");
}

#[test]
fn violations_name_the_cell_and_side() {
    let mut r = ladder();
    r.forbid_edge(0, Dir::W, 0);
    let mut p = open(&r, 2, 1, 1);
    assert_eq!(violations(&p, &[1, 3]), [(0, Dir::E), (1, Dir::W)]);
    assert_eq!(violations(&p, &[0, 1]), [(0, Dir::W)]);
    p.domains[0] = TileSet::single(2);
    assert_eq!(violations(&p, &[1, 1]), [(0, Dir::N)]);
}

#[test]
fn rules_are_symmetric_and_kind_specific() {
    let mut r = Rules::new(3, 2).unwrap();
    r.allow(0, Dir::E, 1, 0);
    let legal = |r: &Rules| {
        [
            r.legal(0, Dir::E, 1, 0),
            r.legal(1, Dir::W, 0, 0),
            r.legal(0, Dir::E, 1, 1),
            r.legal(1, Dir::E, 0, 0),
        ]
    };
    assert_eq!(legal(&r), [true, true, false, false]);
    r.forbid_edge(0, Dir::E, 0);
    assert_eq!(legal(&r), [false; 4]);
    for (tiles, kinds) in [(0, 1), (257, 1), (1, 0)] {
        let refused = Rules::new(tiles, kinds).unwrap_err();
        assert_eq!(refused, WfcError::Vocabulary { tiles, kinds });
    }
    assert!(Rules::new(256, 1).is_ok());
    assert_eq!(
        (Dir::N.turned(3), Dir::E.opposite(), Dir::S.step()),
        (Dir::W, Dir::W, (0, 1))
    );
}

#[test]
fn tile_sets_work_across_words() {
    let a = TileSet::of(&[1, 70, 200]);
    let b = TileSet::of(&[70, 3, 256]);
    let list = |s: TileSet| s.iter().collect::<Vec<_>>();
    assert_eq!(
        (list(a.and(b)), list(a.or(b)), list(a.minus(b))),
        (vec![70], vec![1, 3, 70, 200], vec![1, 200])
    );
    assert_eq!((a.count(), a.first(), a.meets(&b)), (3, Some(1), true));
    assert_eq!(TileSet::empty().first(), None);
    assert_eq!(TileSet::first_n(300).count(), 256);
}

#[test]
fn work_lists_order_cells() {
    let mut q = WorkQueue::new(4);
    for i in [2, 2, 1, 9] {
        q.push(i);
    }
    assert_eq!(q.pop(), Some(2));
    q.push(2);
    assert_eq!([q.pop(), q.pop(), q.pop()], [Some(1), Some(2), None]);
    q.push(3);
    q.clear();
    q.push(3);
    assert_eq!(q.pop(), Some(3));
    let mut f = Frontier::new();
    for (count, priority, cell) in [(3, 1, 0), (2, 9, 1), (2, 4, 2), (1, 0, 3)] {
        f.push(count, priority, cell);
    }
    let order: Vec<_> = std::iter::from_fn(|| f.pop()).collect();
    assert_eq!(order, [(2, 4, 2), (2, 9, 1), (3, 1, 0)]);
}
