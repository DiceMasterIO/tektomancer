//! Dungeons, caves and what a site adds to them (logic/18).
#![allow(
    clippy::unwrap_used,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

mod check;
#[path = "../../../../tests/support/golden.rs"]
mod golden;

use check::{floating_doors, is_floor, unreachable};
use std::collections::BTreeSet;
use std::sync::LazyLock;
use tektomancer_dungeon::site::{self, danger_tier, level_seed, level_sizes, Link, LinkTo};
use tektomancer_dungeon::traps::{place, TrapKind};
use tektomancer_dungeon::{generate, site_seed, Dungeon, ExitKind, Kind, Params};
use tektomancer_scene::{build_scene, Movement, Obscurement, Sq};
use tektomancer_tactical::layout::{AssetRef, EdgeAxis, TacticalLayout, TAG_SECRET};
use tektomancer_tactical::{render_with, Library, RenderOptions, Style, WallRole};

const KINDS: [Kind; 2] = [Kind::Dungeon, Kind::Cave];

static LIB: LazyLock<Library> = LazyLock::new(|| {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/tactical/placeholder"
    );
    Library::load(dir.as_ref()).unwrap()
});

fn params(seed: u64, kind: Kind, (width, height): (u32, u32)) -> Params {
    Params {
        seed,
        kind,
        width,
        height,
    }
}

fn level(seed: u64, kind: Kind, size: (u32, u32)) -> Dungeon {
    generate(&params(seed, kind, size)).unwrap()
}

fn image(layout: &TacticalLayout, seed: u64) -> (u32, u32, Vec<u8>) {
    let opts = RenderOptions {
        ppsq: 32,
        grid: false,
        lighting: true,
    };
    let img = render_with(layout, &LIB, seed, &opts, &Style::default()).unwrap();
    (img.width, img.height, img.data)
}

fn sides(x: u32, y: u32, axis: EdgeAxis) -> [(u32, u32); 2] {
    match axis {
        EdgeAxis::Horizontal => [(x, y), (x, y.wrapping_sub(1))],
        EdgeAxis::Vertical => [(x, y), (x.wrapping_sub(1), y)],
    }
}

/// Every level and its traps, checked against the rules of logic/18 and pinned.
#[test]
fn levels_keep_their_rules_and_bytes() {
    let sizes = [(16, 16), (32, 24), (48, 36), (72, 56), (160, 160)];
    let mut cases = Vec::new();
    let mut trapped = BTreeSet::new();
    for kind in KINDS {
        for size in sizes {
            for seed in 1..=if size.0 > 72 { 1 } else { 8 } {
                let case = format!("{}_{}x{}_{seed}", kind.name(), size.0, size.1);
                let d = level(seed * 104_729, kind, size);
                d.layout.check(&LIB).unwrap();
                let scene = build_scene(&d.layout, &LIB, seed, Some(&d.rules)).unwrap();
                let floor = |x: u32, y: u32| is_floor(&d.layout, x.into(), y.into());

                let start = (d.exits[0].x, d.exits[0].y);
                assert_eq!(unreachable(&scene, start), [], "{case}");
                assert_eq!(floating_doors(&d.layout), [], "{case}");
                for y in 0..size.1 {
                    for x in 0..size.0 {
                        if !floor(x, y) {
                            let i = (y * size.0 + x) as usize;
                            let rules = (scene.movement.0[i], scene.obscured.0[i]);
                            assert_eq!(rules, (Movement::Impassable, Obscurement::Heavy), "{case}");
                        }
                    }
                }
                for wall in &scene.walls {
                    assert!(wall.blocks_movement, "{case}");
                    assert_eq!(wall.open, wall.kind.opens().then_some(false), "{case}");
                }

                let has = |k| d.exits.iter().any(|e| e.kind == k);
                let up = if kind == Kind::Cave {
                    ExitKind::Mouth
                } else {
                    ExitKind::StairsUp
                };
                assert!(has(up) && has(ExitKind::StairsDown), "{case}");
                assert!(d.exits.iter().all(|e| floor(e.x, e.y)), "{case}");

                let traps = place(&d, &scene, seed);
                let doors: BTreeSet<_> = d
                    .doors
                    .iter()
                    .flat_map(|w| sides(w.x, w.y, w.axis))
                    .collect();
                let mut used = BTreeSet::new();
                for t in &traps {
                    let own: Vec<_> = t
                        .door
                        .iter()
                        .flat_map(|&(x, y, a)| sides(x, y, a))
                        .collect();
                    for &(x, y) in t.squares.iter().chain(&t.affected) {
                        assert!(used.insert((x, y)), "{case}: shared ({x},{y})");
                        assert_eq!(scene.movement_at(Sq(x, y)), Movement::Normal, "{case}");
                        assert!(!doors.contains(&(x, y)) || own.contains(&(x, y)), "{case}");
                        let near = |e: &tektomancer_dungeon::Exit| {
                            x.abs_diff(e.x).max(y.abs_diff(e.y)) <= 2
                        };
                        assert!(!d.exits.iter().any(near), "{case}: ({x},{y}) by an exit");
                    }
                    trapped.insert(t.kind);
                }
                cases.push((case, serde_json::to_vec(&(d, traps)).unwrap()));
            }
        }
    }
    // Three of the eleven SRD traps need a statue or a path.
    assert_eq!(trapped.len(), 8, "{trapped:?}");
    golden::check("levels", cases);
}

#[test]
fn renders_are_pinned() {
    let cases = [(Kind::Dungeon, 3), (Kind::Cave, 5)].map(|(kind, seed)| {
        let (w, h, data) = image(&level(seed, kind, (32, 24)).layout, seed);
        (format!("{}_{seed} {w}x{h}", kind.name()), data)
    });
    golden::check("renders", cases);
}

#[test]
fn bad_sizes_and_kinds_are_refused() {
    for (size, ok) in [
        ((16, 160), true),
        ((160, 16), true),
        ((15, 40), false),
        ((40, 15), false),
        ((161, 40), false),
        ((40, 161), false),
    ] {
        for kind in KINDS {
            assert_eq!(
                generate(&params(1, kind, size)).is_ok(),
                ok,
                "{kind:?} {size:?}"
            );
        }
    }
    let parsed = ["dungeon", "cave", "Cave"].map(|s| Kind::parse(s).ok());
    assert_eq!(parsed, [Some(Kind::Dungeon), Some(Kind::Cave), None]);
}

/// I5, I17: a u64 is a decimal string on the wire.
#[test]
fn wire_names_and_seeds_keep_their_form() {
    let p = params(u64::MAX - 7, Kind::Cave, (32, 24));
    let v = serde_json::to_value(p).unwrap();
    assert_eq!(v["seed"], serde_json::json!("18446744073709551608"));
    assert_eq!(serde_json::from_value::<Params>(v).unwrap(), p);
    let number = serde_json::json!({"seed": 9, "kind": "dungeon", "width": 16, "height": 16});
    assert_eq!(serde_json::from_value::<Params>(number).unwrap().seed, 9);
    let traps = [TrapKind::SpikedPit, TrapKind::SphereOfAnnihilation];
    assert_eq!(
        serde_json::to_string(&traps).unwrap(),
        r#"["spiked_pit","sphere_of_annihilation"]"#
    );
}

#[test]
fn site_levels_seeds_and_tiers_are_pinned() {
    let keys = || (0..4000_u64).map(|k| k.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    // 40 %, 40 % and 20 % of sites have one, two and three levels.
    let mut counts = [0_u32; 3];
    for key in keys() {
        counts[level_sizes(key, 1).len() - 1] += 1;
    }
    for (got, want) in counts.iter().zip([1600_u32, 1600, 800]) {
        assert!(got.abs_diff(want) < 120, "{counts:?}");
    }
    let sizes: Vec<_> = keys()
        .take(64)
        .flat_map(|k| [0, 1, 2, 3, 9].map(|min| level_sizes(k, min)))
        .collect();
    let seeds = [(42, 7, 1, 0), (42, 7, 2, 0), (42, 7, 1, 1), (43, 8, 1, 0)].map(|(w, k, l, a)| {
        (
            level_seed(w, k, l, a),
            site_seed(w, i64::from(l), i64::from(a), k),
        )
    });
    golden::check(
        "sites",
        [
            ("sizes".to_owned(), serde_json::to_vec(&sizes).unwrap()),
            ("seeds".to_owned(), serde_json::to_vec(&seeds).unwrap()),
        ],
    );
    let tiers = [(1, 1), (1, 3), (2, 2), (2, 3), (2, 9), (0, 1)].map(|(b, l)| danger_tier(b, l));
    assert_eq!(tiers, [1, 3, 3, 4, 4, 1]);
    assert_eq!(site::MAX_ATTEMPTS, 8);
}

/// logic/18 §site-links: each stairs down and the way up below lead to each
/// other; level 1 leads to the surface and the deepest stairs are sealed.
#[test]
fn links_join_levels_both_ways() {
    for (kind, n) in KINDS.into_iter().flat_map(|k| (1..=3).map(move |n| (k, n))) {
        let levels: Vec<_> = (1..=n)
            .map(|l| {
                level(
                    level_seed(42, 9, l, 0),
                    kind,
                    site::LEVEL_SIZES[l as usize - 1],
                )
            })
            .collect();
        let all = site::links(&levels);
        let at = |i: usize, down: bool| -> Link {
            let is = |l: &&Link| (l.kind == ExitKind::StairsDown) == down;
            *all[i].iter().find(is).unwrap()
        };
        let to = |level: usize, l: Link| LinkTo::Level {
            level: level as u32,
            x: l.x,
            y: l.y,
        };
        assert_eq!(at(0, false).to, LinkTo::Surface);
        assert_eq!(at(n as usize - 1, true).to, LinkTo::Sealed);
        for i in 1..n as usize {
            assert_eq!(at(i - 1, true).to, to(i + 1, at(i, false)));
            assert_eq!(at(i, false).to, to(i, at(i - 1, true)));
        }
    }
}

/// logic/18 §site-image: the sealed image swaps only the stairs down, and an
/// unfound secret door is drawn as plain wall.
#[test]
fn level_images_give_nothing_away() {
    let d = (1..200)
        .map(|seed| level(seed, Kind::Dungeon, (48, 36)))
        .find(|d| d.doors.iter().any(|g| g.secret))
        .unwrap();
    let sealed = site::sealed(&d.layout);
    sealed.check(&LIB).unwrap();
    let mut want = d.layout.clone();
    let stairs = AssetRef::Id("prop.stairs_down".to_owned());
    for p in want.placements.iter_mut().filter(|p| p.asset == stairs) {
        p.asset = AssetRef::Id("prop.stairs_sealed".to_owned());
    }
    assert_eq!(sealed, want);
    assert_ne!(sealed, d.layout);
    let mut plain = d.layout.clone();
    for w in &mut plain.walls {
        if w.kind == WallRole::Door && w.has_tag(TAG_SECRET) {
            w.kind = WallRole::Run;
            w.tags.retain(|t| t != TAG_SECRET);
        }
    }
    assert_ne!(plain.walls, d.layout.walls);
    assert_eq!(image(&plain, 7), image(&d.layout, 7));
}
