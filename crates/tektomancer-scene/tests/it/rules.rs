//! Sight, cover and path cost on drawn maps, and the sidecar's rules.

use crate::{lib, secret_library, Map};
use serde_json::json;
use tektomancer_scene::WallKind;
use tektomancer_scene::{
    build_scene, CoverLevel, EdgeRole, EdgeRule, Movement, RulesCell, Scene, Sq,
};
use tektomancer_tactical::layout::EdgeAxis;
use tektomancer_tactical::{render, RenderOptions};

/// One character for every square, row by row.
fn grid(s: &Scene, answer: impl Fn(Sq) -> char) -> Vec<String> {
    let row = |y| (0..s.width).map(|x| answer(Sq(x, y))).collect();
    (0..s.height).map(row).collect()
}

/// `.` seen from `from`, `#` not.
fn sight(s: &Scene, from: Sq) -> Vec<String> {
    grid(s, |to| if s.line_of_sight(from, to) { '.' } else { '#' })
}

/// Cover against an attacker at `from`: none `.`, half, three-quarters `q`,
/// total `#`.
fn cover(s: &Scene, from: Sq) -> Vec<String> {
    grid(s, |to| match s.cover_between(from, to) {
        CoverLevel::None => '.',
        CoverLevel::Half => 'h',
        CoverLevel::ThreeQuarters => 'q',
        CoverLevel::Total => '#',
    })
}

/// Cost from `from` in 5-ft squares, `#` where there is no way.
fn cost(s: &Scene, from: Sq) -> Vec<String> {
    grid(s, |to| match s.path_cost(from, to) {
        Some(ft) => char::from_digit(ft / 5, 36).unwrap(),
        None => '#',
    })
}

struct Case {
    map: &'static [&'static str],
    sight: &'static str,
    cover: &'static str,
    cost: &'static str,
}

fn check(c: &Case) {
    let m = Map::new(c.map);
    let (s, from) = (m.scene(), Sq(m.from.0, m.from.1));
    let got = [sight(&s, from), cover(&s, from), cost(&s, from)].map(|g| g.join(" "));
    assert_eq!(got, [c.sight, c.cover, c.cost], "{:#?}", c.map);
}

#[rustfmt::skip]
const MAPS: [Case; 4] = [
    // A door blocks sight and the way; a window only the way.
    Case {
        map: &[
            "             ",
            "      |      ",
            "             ",
            "      W      ",
            "             ",
            " @    |      ",
            "             ",
            "      D      ",
            "             ",
        ],
        sight: "...#.. ...... ...### ...###",
        cover: "...qqq ...qqq ...### ...###",
        cost: "222### 112### 012### 112###",
    },
    // The one gap lets sight through and the path round.
    Case {
        map: &[
            "             ",
            "      |      ",
            "             ",
            " @    |      ",
            " ---         ",
            "             ",
            "             ",
        ],
        sight: "...### ...### ###...",
        cover: "...### ...### ##qhhh",
        cost: "112666 012556 543456",
    },
    // A crate, a barrel, a boulder, an oak, a bush and dense cover.
    Case {
        map: &[
            "               ",
            "   . C . . .   ",
            "               ",
            "   . . . R .   ",
            "               ",
            " @ b B . . .   ",
            "               ",
            "   . . . T .   ",
            "               ",
            "   . H . . .   ",
            "               ",
        ],
        sight: ".....## .....## ....... ....... ...#...",
        cover: "...hqqq ..hhhqq ..hhhhh ..hhhhh ....hhh",
        cost: "22#3456 1123#56 02#3456 1123456 2223456",
    },
    // Water is waded or swum, and a 10-ft step is a climb.
    Case {
        map: &[
            "             ",
            " @ ~ . = . . ",
            "             ",
            " . . . . . . ",
            "             ",
            " . h . h . . ",
            "             ",
            " h . . . h . ",
            "             ",
        ],
        sight: "...... ...... ...... ......",
        cover: "...... ...... ...... ......",
        cost: "022445 112345 232445 433355",
    },
];

#[test]
fn drawn_maps() {
    MAPS.iter().for_each(check);
}

#[test]
fn walls_merge_into_runs_split_by_openings() {
    let m = Map::new(&[
        "             ",
        "            |",
        " - - W D D   ",
        "            |",
        "             ",
    ]);
    let got: Vec<_> = (m.scene().walls.iter())
        .map(|w| (w.kind, w.points.clone(), w.open))
        .collect();
    use WallKind::{Door, Wall, Window};
    assert_eq!(
        got,
        [
            (Wall, vec![[0, 1], [2, 1]], None),
            (Window, vec![[2, 1], [3, 1]], None),
            (Door, vec![[3, 1], [4, 1]], Some(false)),
            (Door, vec![[4, 1], [5, 1]], Some(false)),
            (Wall, vec![[6, 0], [6, 2]], None),
        ]
    );
}

#[test]
fn opening_a_door_unblocks_it() {
    let m = Map::new(&["       ", " @D. . ", "       "]);
    let mut s = m.scene();
    let door = 0;
    let state = |s: &Scene| {
        let w = &s.walls[door];
        let blocks = [w.blocks_sight, w.blocks_movement, w.blocks_light];
        let seen = s.line_of_sight(Sq(0, 0), Sq(2, 0));
        (blocks, w.cover, seen, s.path_cost(Sq(0, 0), Sq(2, 0)))
    };
    let shut = ([true; 3], CoverLevel::Total, false, None);
    assert_eq!(state(&s), shut);
    s.set_open(door, true).unwrap();
    assert_eq!(state(&s), ([false; 3], CoverLevel::None, true, Some(10)));
    s.set_open(door, false).unwrap();
    assert_eq!(state(&s), shut);
}

/// A secret or locked door is no spawn entrance.
#[test]
fn only_plain_doors_are_entrances() {
    let entrances = |tag: &str, secret: bool| {
        let mut m = Map::new(&["     ", " . . ", "   D ", " . . ", "     "]);
        m.layout.walls[0].kit = "timber".into();
        if !tag.is_empty() {
            m.layout.walls[0].tags.push(tag.into());
        }
        let library = if secret { &secret_library() } else { lib() };
        let s = build_scene(&m.layout, library, 1, None).unwrap();
        let at: Vec<_> = (s.spawn_hints.entrances.iter())
            .flat_map(|e| e.squares.clone())
            .collect();
        (s.walls[0].kind, s.walls[0].locked, at)
    };
    use WallKind::{Door, Secret};
    let both = vec![Sq(1, 0), Sq(1, 1)];
    assert_eq!(entrances("", false), (Door, false, both));
    assert_eq!(entrances("locked", false), (Door, true, vec![]));
    assert_eq!(entrances("secret", false), (Secret, false, vec![]));
    assert_eq!(entrances("", true), (Secret, false, vec![]));
}

/// logic/12 §scene-sidecar: a sidecar's `false` is no opinion about props.
#[test]
fn a_sidecar_false_never_clears_catalogue_blocking() {
    let mut m = Map::new(&["         ", " b R B T ", "         "]);
    let plain = m.scene();
    for c in &mut m.rules.squares {
        c.difficult = Some(false);
        c.blocks_movement = Some(false);
        c.blocks_sight = Some(false);
        c.cover = Some(CoverLevel::None);
    }
    let s = m.scene();
    assert_eq!(
        (s.movement, s.cover, s.obscured),
        (plain.movement, plain.cover, plain.obscured)
    );
}

/// logic/12 §scene-sidecar: a deck is walked at its own level over water,
/// and a parapet edge blocks movement but not sight or the drawn light.
#[test]
fn a_bridge_follows_the_sidecar() {
    let mut m = Map::new(&[
        "       ", " = = = ", " - - - ", " = = = ", "       ", " = = = ", "       ",
    ]);
    for x in 0..3 {
        let c = m.rules.cell_mut(x, 1).unwrap();
        c.deck = Some(true);
        c.set_ext("deck_elevation_ft", 15.into());
        m.rules.edges.push(EdgeRule {
            x,
            y: 1,
            axis: EdgeAxis::Horizontal,
            role: EdgeRole::Parapet,
            blocks_movement: true,
            blocks_sight: false,
            cover: CoverLevel::Half,
        });
    }
    let s = m.scene();
    let parapet = &s.walls[0];
    let blocks = [
        parapet.blocks_movement,
        parapet.blocks_sight,
        parapet.blocks_light,
    ];
    assert_eq!(
        (blocks, parapet.cover),
        ([true, false, true], CoverLevel::Half)
    );
    let elevation: Vec<_> = (0..9).map(|i| s.elevation_ft.0[i]).collect();
    assert_eq!(elevation, [0, 0, 0, 15, 15, 15, 0, 0, 0]);
    assert_eq!(s.path_cost(Sq(0, 1), Sq(2, 1)), Some(10));
    assert_eq!(s.path_cost(Sq(1, 0), Sq(1, 1)), None);
}

/// A 5-ft step touching cliff ground is a climb; elsewhere it is not.
#[test]
fn a_step_onto_cliff_ground_is_a_climb() {
    let mut m = Map::new(&["         ", " . . . . ", "         "]);
    for (x, ft) in [(1, 5), (2, 5), (3, 10)] {
        m.layout.squares[x].elevation_ft = ft;
    }
    m.layout.squares[1].ground = "cliff".into();
    assert_eq!(m.scene().climb.0, [1 << 2, 1 << 6, 0, 0]);
}

/// The picture and the rules agree: a square a light changes is a square
/// the scene sees from the light.
#[test]
fn lit_squares_are_squares_the_scene_sees() {
    let mut m = Map::new(&[
        "                     ",
        " . . . .|. . . . . . ",
        "                     ",
        " . . . .D. . . . . . ",
        "           - - G -   ",
        " . . . .W. . . . . . ",
        "                     ",
        " . . . .|. . . . . . ",
        "                     ",
    ]);
    let o = RenderOptions {
        ppsq: 32,
        grid: false,
        lighting: true,
    };
    let dark = render(&m.layout, lib(), 5, &o).unwrap();
    let scene = m.scene();
    let mut checked = 0;
    for (x, y) in [(1.5, 1.5), (6.5, 0.5), (7.5, 3.5), (4.5, 2.5)] {
        m.layout.lights = vec![tektomancer_tactical::layout::LightSource {
            x,
            y,
            radius_ft: 30,
            colour: [255, 200, 120],
        }];
        let lit = render(&m.layout, lib(), 5, &o).unwrap();
        // A euclidean disc never exceeds the grid distance by over a quarter.
        let seen = scene.visible_squares(Sq(x as u32, y as u32), 30 * 5 / 4);
        for q in (0..4).flat_map(|y| (0..10).map(move |x| Sq(x, y))) {
            let (a, b) = (
                lit.get(q.0 * 32 + 16, q.1 * 32 + 16),
                dark.get(q.0 * 32 + 16, q.1 * 32 + 16),
            );
            let delta: u32 = (0..3).map(|c| u32::from(a[c].abs_diff(b[c]))).sum();
            if delta >= 6 {
                checked += 1;
                assert!(seen.contains(&q), "light {x},{y} lights {q:?}");
            }
        }
    }
    assert!(checked > 30, "{checked}");
}

/// Layers merge: the stronger cover and either `difficult` hold, other
/// fields take the upper layer's word, `ext` keys are unioned.
#[test]
fn sidecar_cells_merge() {
    let cell = |v: serde_json::Value| serde_json::from_value::<RulesCell>(v).unwrap();
    let mut lower = cell(json!({
        "difficult": true, "cover": "half", "water_depth_ft": 3,
        "blocks_sight": true, "ext": {"a": 1, "b": 1}
    }));
    lower.merge_from(&cell(json!({
        "difficult": false, "cover": "none", "water_depth_ft": 6,
        "lightly_obscured": true, "blocks_movement": true, "deck": true,
        "deck_elevation_ft": 15, "ext": {"b": 2}
    })));
    let want = cell(json!({
        "difficult": true, "cover": "half", "water_depth_ft": 6,
        "blocks_sight": true, "lightly_obscured": true, "blocks_movement": true,
        "deck": true, "deck_elevation_ft": 15, "ext": {"a": 1, "b": 2}
    }));
    assert_eq!(lower, want);
    lower.merge_from(&RulesCell::default());
    assert_eq!(lower, want);
    let mut bare = RulesCell::default();
    bare.merge_from(&want);
    assert_eq!(bare, want);
    let stated = [CoverLevel::None, CoverLevel::Half].map(RulesCell::stated_cover);
    assert_eq!(stated, [None, Some(CoverLevel::Half)]);
    assert_eq!([false, true].map(RulesCell::flag), [None, Some(true)]);
    let mut deck = RulesCell::default();
    deck.set_ext("deck_elevation_ft", 7.into());
    assert_eq!(deck.deck_level_ft(), Some(7));
    deck.set_deck_level(9);
    assert_eq!(
        (
            deck.deck_level_ft(),
            &deck.ext.unwrap()["deck_elevation_ft"]
        ),
        (Some(9), &json!(9))
    );
}

#[test]
fn squares_outside_a_scene_are_impassable() {
    let s = Map::new(&["     ", " C . ", "     "]).scene();
    let at = |q| (s.movement_at(q), s.cover_at(q));
    assert_eq!(at(Sq(0, 0)), (Movement::Impassable, CoverLevel::Half));
    assert_eq!(at(Sq(2, 0)), (Movement::Impassable, CoverLevel::None));
    assert!(!s.line_of_sight(Sq(0, 0), Sq(2, 0)));
    assert_eq!(s.cover_between(Sq(0, 0), Sq(2, 0)), CoverLevel::Total);
    assert_eq!(s.path_cost(Sq(0, 0), Sq(0, 1)), None);
    assert_eq!(s.visible_squares(Sq(0, 1), 30), []);
}

#[test]
fn runs_apart_in_any_way_stay_apart() {
    let mut m = Map::new(&["         "; 9]);
    for (x, y) in [(0, 0), (1, 1), (0, 2), (2, 2), (0, 3), (1, 3), (0, 4)] {
        m.edge(EdgeAxis::Horizontal, x, y, '-');
    }
    m.layout.walls[5].kit = "timber".into();
    m.edge(EdgeAxis::Vertical, 4, 1, '|');
    let got: Vec<_> = (m.scene().walls.into_iter())
        .map(|w| (w.points, w.kit))
        .collect();
    let run = |a, b, kit: &str| (vec![a, b], kit.to_string());
    #[rustfmt::skip]
    let want = [
        run([0, 0], [1, 0], "stone"),
        run([1, 1], [2, 1], "stone"),
        run([0, 2], [1, 2], "stone"),
        run([2, 2], [3, 2], "stone"),
        run([0, 3], [1, 3], "stone"),
        run([1, 3], [2, 3], "timber"),
        run([0, 4], [1, 4], "stone"),
        run([4, 1], [4, 2], "stone"),
    ];
    assert_eq!(got, want);
}

/// Dense squares touching only at a corner close the gap between them.
#[test]
fn a_closed_corner_of_dense_cover_blocks_sight() {
    let through = |rows: &[&str]| Map::new(rows).scene().line_of_sight(Sq(0, 0), Sq(1, 1));
    assert!(!through(&["     ", " . H ", "     ", " H . ", "     "]));
    assert!(through(&["     ", " . H ", "     ", " . . ", "     "]));
}

/// Grid distance counts a diagonal step as one square; sight reaches squares
/// at the radius itself and stops at walls.
#[test]
fn visible_squares_reach_the_radius_and_stop_at_walls() {
    let s = Map::new(&["           ", " . . .|. . ", "           "]).scene();
    let ix = s.queries();
    let far = [(Sq(0, 0), Sq(3, 3)), (Sq(1, 4), Sq(5, 2))].map(|(a, b)| ix.distance_ft(a, b));
    assert_eq!(far, [15, 20]);
    let seen = [5, 10, 25].map(|ft| s.visible_squares(Sq(0, 0), ft).len());
    assert_eq!(seen, [2, 3, 3]);
}

#[test]
fn a_traced_hole_is_its_own_loop() {
    let mut mask = [true; 9];
    mask[4] = false;
    assert_eq!(
        tektomancer_scene::regions::trace(&mask, 3, 3),
        [
            vec![[0, 0], [3, 0], [3, 3], [0, 3]],
            vec![[1, 1], [1, 2], [2, 2], [2, 1]],
        ]
    );
}

/// An oak gives cover at its trunk only, so one anchored off the map gives none.
#[test]
fn an_anchor_off_the_map_marks_no_square() {
    let covered = |x, y| {
        let mut m = Map::new(&["       "; 7]);
        m.put("veg.tree_oak", x, y);
        let cover = m.scene().cover.0;
        cover.iter().filter(|&&c| c != CoverLevel::None).count()
    };
    assert_eq!(covered(1.5, 1.5), 1);
    for (x, y) in [(-0.5, 1.5), (1.5, -0.5), (3.5, 1.5), (1.5, 3.5)] {
        assert_eq!(covered(x, y), 0, "{x},{y}");
    }
}
