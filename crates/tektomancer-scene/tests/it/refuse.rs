//! Refused layouts, sidecars and documents, and the published JSON.

use crate::{lib, Map};
use serde_json::{json, Value};
use tektomancer_scene::squares::derive;
use tektomancer_scene::{build_scene, regions, scene_debug_png, RulesSidecar, Scene, SceneError};

fn map() -> Map {
    Map::new(&["       ", " . . . ", " -     ", " . . . ", "       "])
}

fn kind(e: &SceneError) -> String {
    let debug = format!("{e:?}");
    debug.chars().take_while(|c| c.is_alphanumeric()).collect()
}

#[test]
fn inconsistent_inputs_are_refused() {
    let m = map();
    let mut short = m.layout.clone();
    short.squares.truncate(5);
    let mut unknown = m.layout.clone();
    unknown.squares[0].ground = "lava".into();
    let narrow = RulesSidecar::empty(2, 2);
    let mut old = RulesSidecar::empty(3, 2);
    old.format_version = 1;
    let mut thin = RulesSidecar::empty(3, 2);
    thin.squares.pop();
    let built = |l, r| kind(&build_scene(l, lib(), 1, r).unwrap_err());
    assert_eq!(built(&short, None), "Tactical");
    assert_eq!(built(&unknown, None), "Tactical");
    for rules in [&narrow, &old, &thin] {
        assert_eq!(built(&m.layout, Some(rules)), "Sidecar");
        assert_eq!(
            kind(&derive(&m.layout, &[], Some(rules)).unwrap_err()),
            "Sidecar"
        );
    }
    assert_eq!(kind(&derive(&short, &[], None).unwrap_err()), "Schema");
    assert!(RulesSidecar::empty(3, 2)
        .overlay(&narrow, |_| true)
        .is_err());
    let mut s = m.scene();
    assert_eq!(kind(&s.set_open(0, true).unwrap_err()), "Wall");
    assert_eq!(kind(&s.set_open(99, true).unwrap_err()), "Wall");
    for ppsq in [7, 257] {
        assert_eq!(kind(&scene_debug_png(&s, ppsq).unwrap_err()), "Options");
    }
    s.width = 2_000;
    assert_eq!(kind(&scene_debug_png(&s, 16).unwrap_err()), "Options");
}

/// Scene documents come from untrusted sources. A zero side with a huge
/// other one, or a huge wall, would allocate gigabytes on indexing.
#[test]
fn hostile_scene_documents_are_refused() {
    let good: Value = serde_json::from_str(&map().scene().to_json().unwrap()).unwrap();
    assert!(Scene::from_json(&good.to_string()).is_ok());
    let parse = |changes: &[(&str, Value)]| {
        let mut doc = good.clone();
        for (at, value) in changes {
            *doc.pointer_mut(at).unwrap() = value.clone();
        }
        Scene::from_json(&doc.to_string())
    };
    let empty = |w: u32, h: u32| {
        let mut changes = vec![("/width", json!(w)), ("/height", json!(h))];
        for layer in [
            "/movement",
            "/climb",
            "/cover",
            "/obscured",
            "/elevation_ft",
            "/water_depth_ft",
        ] {
            changes.push((layer, json!([])));
        }
        parse(&changes)
    };
    for (w, h) in [(u32::MAX, 0), (0, u32::MAX), (0, 0)] {
        assert_eq!(kind(&empty(w, h).unwrap_err()), "Schema", "{w}x{h}");
    }
    for (at, value) in [
        ("/format_version", json!(2)),
        ("/walls/0/points", json!([[0, 0], [u32::MAX, 0]])),
        ("/walls/0/points", json!([[0, 0], [0, 3]])),
        ("/walls/0/points", json!([[0, 0], [2, 2]])),
        ("/walls/0/points", json!([[1, 1]])),
        ("/movement", json!([[5, "normal"]])),
        ("/climb", json!([[7, 0]])),
        ("/cover", json!([[5, "none"]])),
        ("/obscured", json!([[5, "clear"]])),
        ("/elevation_ft", json!([[5, 0]])),
        ("/water_depth_ft", json!([[5, 0]])),
        // One past the 4,194,304-square cap.
        ("/climb", json!([[4_194_305, 0]])),
    ] {
        assert!(parse(&[(at, value.clone())]).is_err(), "{at} {value}");
    }
}

#[test]
fn published_json_names() {
    let mut s = map().scene();
    s.seed = u64::MAX;
    let text = s.to_json().unwrap();
    assert!(!text.contains('\n'));
    assert!(text.contains(r#""seed":"18446744073709551615""#), "{text}");
    assert!(text.contains(r#""movement":[[6,"normal"]]"#), "{text}");
    // Documents written before tokens existed still load.
    let old = text.replace(r#","tokens":[]"#, "");
    assert_ne!(old, text);
    assert!(Scene::from_json(&old).unwrap().tokens.is_empty());
    let mut back = Scene::from_json(&text).unwrap();
    back.tokens.push(tektomancer_scene::TokenSlot {
        npc_id: "9007199254740993".into(),
        x: 0.5,
        y: 1.5,
        facing: 90,
    });
    assert_eq!(Scene::from_json(&back.to_json().unwrap()).unwrap(), back);

    let sparse = r#"{"format_version":2,"width":2,"height":1,"squares":[
        {},{"difficult":true,"cover":"full","blocks_sight":true}]}"#;
    let rules = RulesSidecar::from_json(sparse).unwrap();
    rules.check(2, 1).unwrap();
    assert_eq!(
        serde_json::to_string(&rules).unwrap(),
        r#"{"format_version":2,"width":2,"height":1,"squares":[{},{"difficult":true,"cover":"total","blocks_sight":true}]}"#
    );
    assert!(RulesSidecar::from_json(r#"{"format_version":2,"colour":1}"#).is_err());
}

#[test]
fn tracing_a_checkerboard_is_near_linear() {
    // 131,072 one-square rings. Rescanning the mask for each ring took
    // minutes.
    let (w, h) = (512u32, 512u32);
    let mask: Vec<bool> = (0..w * h).map(|i| (i % w + i / w) % 2 == 0).collect();
    let start = std::time::Instant::now();
    assert_eq!(regions::trace(&mask, w, h).len(), (w * h / 2) as usize);
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}
