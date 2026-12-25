//! What must hold between replies, whatever their digests say.

use crate::http::{get, plain, settled, Server};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use tektomancer_blocks::{crop, Cut};
use tektomancer_npc::Npc;
use tektomancer_scene::squares::{covered, resolve_known};
use tektomancer_scene::RulesSidecar;
use tektomancer_server::overview::{Overlay, Style, TileFormat};
use tektomancer_server::tactical::key::render_seed;
use tektomancer_server::tactical::Anchor;
use tektomancer_server::tiles::decode_rgb;
use tektomancer_settle::model::Tier;
use tektomancer_tactical::catalog::Layer;
use tektomancer_tactical::TacticalLayout;
use tektomancer_town::plan::params::Params;
use tektomancer_town::plan::types::FocalKind;

/// A cell of town 2 where notables stand by day and by night.
const TOWN: &str = "/v1/tactical/cell/732/1081";

fn json(uri: &str) -> Value {
    get(settled(), uri).json()
}

fn list(body: &Value) -> &Vec<Value> {
    body.as_array().unwrap()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

/// Part of a body as the type that wrote it.
fn read<T: DeserializeOwned>(part: &Value) -> T {
    serde_json::from_value(part.clone()).unwrap()
}

/// The pixels of a PNG.
fn picture(server: &Server, uri: &str) -> Vec<u8> {
    decode_rgb(&get(server, uri).body).unwrap().pixels
}

/// logic/16 invariant 5: the cells `gx` and `gx + 1` drawn alone are the
/// window of both.
fn assert_joined(server: &Server, (gx, gy): (u32, u32), ppsq: usize, look: &str) {
    let q = format!("ppsq={ppsq}{look}");
    let cell = |gx| picture(server, &format!("/v1/tactical/cell/{gx}/{gy}.png?{q}"));
    let (west, east, row) = (cell(gx), cell(gx + 1), 64 * ppsq * 3);
    let rows = west.chunks(row).zip(east.chunks(row));
    let joined: Vec<u8> = rows.flat_map(|(w, e)| [w, e].concat()).collect();
    let window = format!("/v1/tactical/window.png?gx0={gx}&gy0={gy}&w=2&h=1&{q}");
    assert!(picture(server, &window) == joined, "{window}");
}

/// Cell 529,812 once differed by a few bytes in both looks.
#[test]
fn neighbouring_cell_images_join_into_the_window() {
    assert_joined(plain(), (529, 812), 32, "");
}

#[test]
fn neighbouring_graded_images_join_too() {
    assert_joined(plain(), (529, 812), 32, "&world_grade=1");
}

/// Squares, walls, rules, placements and lights, borders included.
#[test]
fn a_window_is_its_cells_side_by_side() {
    assert_joined(settled(), (732, 1081), 16, "");
    let window = json("/v1/tactical/window?gx0=732&gy0=1081&w=2&h=1");
    let (layout, rules): (TacticalLayout, _) = (read(&window["layout"]), read(&window["rules"]));
    let (w, h) = (64, 64);
    for (x, uri) in [(0, TOWN), (64, "/v1/tactical/cell/733/1081")] {
        let (cell, cut) = (json(uri), Cut { x, y: 0, w, h });
        let part: TacticalLayout = read(&cell["layout"]);
        assert_eq!(crop::layout(&layout, cut, &part.name), part);
        assert_eq!(crop::rules(&rules, cut), read(&cell["rules"]));
    }
}

/// The image, the body and `/scene` resolve assets with one seed.
#[test]
fn a_map_has_one_scene() {
    let (mut body, route) = (json(TOWN), json(&format!("{TOWN}/scene")));
    assert_eq!(body["scene"]["seed"], body["render_seed"]);
    let origin = body["scene"].as_object_mut().unwrap().remove("origin_gs");
    assert_eq!(origin, Some(route["origin_gs"].clone()));
    assert_eq!(body["scene"], route["scene"]);
    let level = |route| json(&format!("/v1/tactical/dungeon{route}?seed=9&w=32&h=24"));
    let name = Anchor::Name(text(&level("")["layout"]["name"]).into());
    assert_eq!(level("/scene")["seed"], render_seed(42, &name).to_string());
}

/// logic/12 §scene-tokens, logic/16 invariant 8: a notable stands in one
/// cell, at work by day, never on furniture, and can be looked up.
#[test]
fn tokens_stand_once_and_where_they_belong() {
    let tactical = &settled().tactical;
    let (library, seed) = (tactical.library(), tactical.world_render_seed());
    for time in ["day", "night"] {
        let mut seen = BTreeSet::new();
        for cell in ["732/1080", "733/1080", "732/1081", "733/1081"] {
            let cell = format!("/v1/tactical/cell/{cell}");
            let body = json(&cell);
            let (layout, rules): (_, RulesSidecar) = (read(&body["layout"]), read(&body["rules"]));
            let props = resolve_known(&layout, library, seed);
            let props = props.iter().filter(|p| p.asset.layer == Layer::Prop);
            let furniture: Vec<_> = props.flat_map(|p| covered(p.rect, 64, 64)).collect();
            for token in list(&json(&format!("{cell}/scene?time={time}"))["tokens"]) {
                let id = text(&token["npc_id"]);
                assert!(seen.insert(id.to_owned()), "{time}: {id} stands twice");
                let person: Npc = read(&json(&format!("/v1/npc/{id}")));
                let work = person.workplace_building.filter(|_| time == "day");
                let (building, kind) = match work {
                    Some(building) => (building, "worker"),
                    None => (person.home_building, "resident"),
                };
                let at: (u32, u32) = (read(&token["x"]), read(&token["y"]));
                assert!(!furniture.contains(&at), "{time}: {id} on furniture");
                let square = rules.cell(at.0, at.1).unwrap().ext.as_ref().unwrap();
                let place = [&token["building_id"], &token["kind"], &token["name"]];
                assert_eq!(json!(place), json!([building, kind, person.name.full()]));
                assert_eq!(square["building"], token["building_id"]);
            }
        }
        assert!(seen.len() > 5, "{time}: {}", seen.len());
    }
}

/// The cell the world map marks as a village holds its market and, at night,
/// its people (logic/09): a bridge outside once dragged whole plans away.
#[test]
fn a_village_stands_on_its_own_cell() {
    let people = settled().people.as_ref().unwrap();
    let all = &people.files.settlements.settlements;
    let small = |tier| matches!(tier, Tier::Village | Tier::Hamlet);
    for s in all.iter().filter(|s| small(s.tier)).step_by(30) {
        let id = s.id.get();
        let plan = people.plan(id).unwrap();
        let Some(plan) = plan.as_ref() else { continue };
        let site = tektomancer_people::town::site(people.files.settlement(id).unwrap().1).unwrap();
        let off = plan.focal.market.dist(site.position());
        let moved = matches!(plan.focal.kind, FocalKind::Harbour | FocalKind::Castle);
        assert!(moved || off <= Params::for_site(&site, 1.0).r_core, "{id}");
    }
    let river = all.iter().filter(|s| s.tier == Tier::Village && s.riverine);
    let s = river.max_by_key(|s| s.population).unwrap();
    let cell = format!("{}/{}", s.cell_x, s.cell_y);
    let scene = json(&format!("/v1/tactical/cell/{cell}/scene?time=night"));
    let at_home = |t: &Value| t["settlement_id"] == json!(s.id);
    assert!(list(&scene["tokens"]).iter().any(at_home));
}

/// logic/18 §site-entrance: a party can stand on and around the entrance
/// and walk out of the cell.
#[test]
fn a_site_entrance_is_open_ground() {
    for site in plain().sites.all().iter().step_by(6) {
        let place = format!("{}/{}", site.cell.0, site.cell.1);
        let cell = get(plain(), &format!("/v1/tactical/cell/{place}")).json();
        let mut placed = list(&cell["layout"]["placements"]).iter();
        let marked = placed.any(|p| p["asset"]["id"] == "prop.cave_mouth");
        assert!(marked, "{place}");
        let rules = list(&cell["rules"]["squares"]);
        let open = |x: usize, y: usize| rules[y * 64 + x]["blocks_movement"] != true;
        for (x, y) in (30..35).flat_map(|y| (30..35).map(move |x| (x, y))) {
            let water = &cell["layout"]["squares"][y * 64 + x]["water_depth_ft"];
            assert!(open(x, y) && *water == 0, "{place}: {x},{y}");
        }
        let (mut reached, mut queue, mut out) = (BTreeSet::new(), vec![(32, 32)], false);
        while let Some((x, y)) = queue.pop() {
            out |= x.max(y) > 63;
            if !out && open(x, y) && reached.insert((x, y)) {
                let before = |v: usize| v.wrapping_sub(1);
                queue.extend([(x + 1, y), (before(x), y), (x, y + 1), (x, before(y))]);
            }
        }
        assert!(out, "{place} is walled in");
    }
}

/// logic/18 §site-links: levels go down from the surface to one sealed
/// stair, each the dungeon its seed names.
#[test]
fn a_sites_levels_are_a_chain_of_dungeons() {
    for site in list(&json("/v1/sites")["sites"]).iter().step_by(3) {
        let (id, kind) = (text(&site["id"]), text(&site["kind"]));
        assert_eq!(site["settlement_id"].is_null(), kind == "cave");
        let levels = list(&site["levels"]);
        let first = levels[0]["danger_tier"].as_u64().unwrap();
        for (n, level) in (1..).zip(levels) {
            assert_eq!(level["danger_tier"], first + n - 1);
            let body = json(&format!("/v1/sites/{id}/levels/{n}"));
            let (seed, w, h) = (text(&level["seed"]), &level["width"], &level["height"]);
            let same = format!("/v1/tactical/dungeon?seed={seed}&kind={kind}&w={w}&h={h}");
            assert_eq!(body["dungeon"], json(&same));
            let links = |to: &str| {
                let links = list(&body["links"]).iter();
                links.filter(|link| link["to"] == to).count()
            };
            let ends = [n == 1, n == levels.len() as u64].map(usize::from);
            assert_eq!([links("surface"), links("sealed")], ends, "{id} level {n}");
        }
    }
    // Only the deepest stair down is drawn blocked.
    let site = json("/v1/sites/16082272973977122710");
    for (n, level) in (1..).zip(list(&site["levels"])) {
        let image = format!("/v1/sites/16082272973977122710/levels/{n}.png?ppsq=64");
        let q = format!("seed={}&w=32&h=24&ppsq=64", text(&level["seed"]));
        let open = picture(settled(), &format!("/v1/tactical/dungeon.png?{q}"));
        let blocked = picture(settled(), &image) != open;
        assert_eq!(blocked, n == 2, "level {n}");
    }
}

/// logic/18 §site-place: without settlements there is nothing to hang a
/// dungeon on, and no town to make a cave safer.
#[test]
fn an_unsettled_world_has_caves_only() {
    let sites = plain().sites.all();
    assert!(sites.len() > 20);
    for s in sites {
        assert_eq!(
            (s.kind, s.settlement),
            (tektomancer_dungeon::Kind::Cave, None)
        );
        assert_eq!(s.levels[0].danger_tier, 2);
    }
}

#[test]
fn the_deepest_overview_tiles_are_the_overview() {
    let (overview, query) = (&settled().overview, &settled().query);
    let look = (Style::Classic, Overlay::Political);
    let whole = overview.png(query, 512, look, false).unwrap();
    let tile = |y| {
        let look = (TileFormat::Png, look.0, false, look.1);
        let tile = overview.tile(query, (1, 0, y), look).unwrap();
        decode_rgb(&tile).unwrap().pixels
    };
    assert!(decode_rgb(&whole).unwrap().pixels == [tile(0), tile(1)].concat());
}

/// A pixel of the overview is 16 x 16 pixels of relief level 5. So reduced, a
/// tile on the coast has the sea where the overview has it, and not a quarter
/// tile away.
#[test]
fn relief_levels_continue_the_overview_pyramid() {
    let overview = picture(plain(), "/v1/overview.png?quality=512&style=classic");
    let tile = get(plain(), "/v1/tiles/relief/5/7/11.webp").body;
    let mut image = image_webp::WebPDecoder::new(std::io::Cursor::new(tile)).unwrap();
    let mut pixels = vec![0; image.output_buffer_size().unwrap()];
    image.read_image(&mut pixels).unwrap();
    let sea = |pixel: &[u8]| pixel[2] > pixel[0];
    let differ = |x0: usize, y0: usize| {
        let differs = |i: &usize| {
            let (x, y) = (i % 16, i / 16);
            let middle = &pixels[((y * 16 + 8) * 256 + x * 16 + 8) * 4..];
            sea(middle) != sea(&overview[((y0 + y) * 256 + x0 + x) * 3..])
        };
        (0..256).filter(differs).count()
    };
    let (x, y) = (7 * 16, 11 * 16);
    for (x1, y1) in [(x - 4, y), (x + 4, y), (x, y - 4), (x, y + 4)] {
        assert!(4 * differ(x, y) < differ(x1, y1), "{x1},{y1}");
    }
}

/// logic/13 §npc-queries: pages list everyone once, in order, whatever
/// their size, and each entry resolves by its reference and by its id.
#[test]
fn pages_list_everyone_once() {
    let everyone = |limit| {
        let (mut people, mut cursor) = (Vec::new(), String::new());
        loop {
            let page = json(&format!("/v1/npcs?settlement=46&limit={limit}{cursor}"));
            people.extend(list(&page["npcs"]).clone());
            let Some(next) = page["next_cursor"].as_str() else {
                return people;
            };
            cursor = format!("&cursor={next}");
        }
    };
    let all = everyone(200);
    assert_eq!((all.len(), &all), (126, &everyone(37)));
    let place = |e: &Value| -> Vec<u64> {
        let parts = text(&e["npc_ref"]).split('.');
        parts.map(|n| n.parse().unwrap()).collect()
    };
    assert!(all.is_sorted_by(|a, b| place(a) < place(b)));
    for e in all.iter().step_by(9) {
        let (by_ref, id) = (text(&e["npc_ref"]), text(&e["npc"]["id"]));
        assert_eq!(json(&format!("/v1/npc/{by_ref}")), e["npc"]);
        assert_eq!(json(&format!("/v1/npc/{id}?settlement=46")), e["npc"]);
    }
    let notables = all.iter().filter(|e| e["notable"] == true);
    let notables: Vec<&Value> = notables.map(|e| &e["npc"]).collect();
    assert_eq!(json!(notables), json("/v1/settlements/46/npcs")["npcs"]);
}
