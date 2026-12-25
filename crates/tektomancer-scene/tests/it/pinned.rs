//! Digests of whole scenes, their debug pictures and the folded sidecar.

use crate::{golden, lib, secret_library, Map};
use tektomancer_scene::{build_scene, scene_debug_png, RulesSidecar, Scene};
use tektomancer_tactical::layouts;

/// Walls of every kind, props, water, heights, lights and open ground.
fn everything() -> Map {
    let mut m = Map::new(&[
        "                         ",
        " . . . .|. b . ~ = . . . ",
        "                         ",
        " . C . .D. b . ~ = . . . ",
        " - W - -                 ",
        " . . . .|. . . . . . . . ",
        "         G       - - -   ",
        " T . R .|. B . h . . H . ",
        "                         ",
        " . . . . . . . . . . . . ",
        "                         ",
    ]);
    m.layout
        .lights
        .push(tektomancer_tactical::layout::LightSource {
            x: 2.0,
            y: 2.0,
            radius_ft: 15,
            colour: [255, 200, 120],
        });
    m.put("prop.brazier", 10.5, 4.5);
    m
}

fn scenes() -> Vec<Scene> {
    let built = layouts::all().into_iter().map(|l| {
        let empty = RulesSidecar::empty(l.width, l.height);
        let s = build_scene(&l, lib(), 7, Some(&empty)).unwrap();
        // An empty sidecar changes nothing.
        assert_eq!(s, build_scene(&l, lib(), 7, None).unwrap());
        s
    });
    let mut mine = everything().scene();
    mine.name = "everything".into();
    let mut secret = build_scene(&everything().layout, &secret_library(), u64::MAX, None).unwrap();
    secret.name = "secret".into();
    built.chain([mine, secret]).collect()
}

#[test]
fn scenes_and_debug_pictures() {
    let cases = scenes().into_iter().flat_map(|s| {
        let json = s.to_json().unwrap();
        assert_eq!(Scene::from_json(&json).unwrap(), s);
        assert_eq!(Scene::from_json(&s.to_json_pretty().unwrap()).unwrap(), s);
        [
            (format!("{}/json", s.name), json.into_bytes()),
            (format!("{}/png", s.name), scene_debug_png(&s, 16).unwrap()),
        ]
    });
    golden::check("scenes", cases);
}

/// What `tektomancer-blocks` and `tektomancer-fields` take from placements: the folded
/// sidecar, also after one window's rules are laid over another's.
#[test]
fn folded_sidecars() {
    use tektomancer_scene::squares::{fold_placements, resolve_known};
    let mut maps = layouts::all();
    maps.push(everything().layout);
    let cases = maps.iter().map(|l| {
        let mut rules = RulesSidecar::empty(l.width, l.height);
        fold_placements(&mut rules, &resolve_known(l, lib(), 7));
        let mut over = everything().rules;
        if (l.width, l.height) == (over.width, over.height) {
            over.overlay(&rules, |i| i % 2 == 0).unwrap();
            rules = over;
        }
        (l.name.clone(), serde_json::to_vec(&rules).unwrap())
    });
    golden::check("sidecars", cases);
}
