//! Who takes a square when layers meet, on rows of a few squares (logic/09
//! §reservations).

use crate::{library, prop, wall};
use tektomancer_blocks::headland;
use tektomancer_blocks::overlays::{compose_all, compose_over};
use tektomancer_blocks::{BlocksError, OverlayCtx, OverlayLayer, Overlays, Owner};
use tektomancer_scene::{RulesCell, RulesSidecar};
use tektomancer_tactical::layout::{EdgeAxis, LightSource, Square, TacticalLayout};
use Owner::{Croft, Fields, Natural, Shore, Site, Town, Verge, Water, Ways};

/// A layer of `ground` over a row. `#` claims a square, `~` claims it softly,
/// `.` leaves it.
fn layer(ground: &str, claims: &str) -> OverlayLayer {
    let width = u32::try_from(claims.len()).unwrap();
    OverlayLayer {
        layout: TacticalLayout::new("t", width, 1, ground),
        rules: RulesSidecar::empty(width, 1),
        owned: claims.chars().map(|c| c != '.').collect(),
        soft: claims.chars().map(|c| c == '~').collect(),
        elevation: Vec::new(),
        review: Vec::new(),
    }
}

/// A row of squares as layers are laid over it.
struct Row {
    layout: TacticalLayout,
    rules: RulesSidecar,
    owners: Vec<Owner>,
}

impl Row {
    /// Squares of `ground` under so many feet of water each.
    fn new(ground: &str, depths: &[u8]) -> Self {
        let width = u32::try_from(depths.len()).unwrap();
        let mut layout = TacticalLayout::new("t", width, 1, ground);
        for (square, depth) in layout.squares.iter_mut().zip(depths) {
            square.water_depth_ft = *depth;
        }
        let owners = layout.squares.iter().map(Owner::of_base).collect();
        Self {
            layout,
            rules: RulesSidecar::empty(width, 1),
            owners,
        }
    }

    fn lay(&mut self, owner: Owner, layer: &OverlayLayer) -> usize {
        self.lay_over(owner, layer, None).unwrap()
    }

    /// Lays a layer whose water is judged by `terrain`'s.
    fn lay_over(
        &mut self,
        owner: Owner,
        layer: &OverlayLayer,
        terrain: Option<&TacticalLayout>,
    ) -> Result<usize, BlocksError> {
        let (rules, owners) = (&mut self.rules, &mut self.owners);
        compose_over(&mut self.layout, rules, owners, layer, owner, terrain)
    }

    /// One value of every square.
    fn all<T>(&self, of: fn(&Square) -> T) -> Vec<T> {
        self.layout.squares.iter().map(of).collect()
    }
}

#[test]
fn claims_go_by_precedence() {
    let mut row = Row::new("forest_floor", &[0; 3]);
    assert_eq!(row.lay(Ways, &layer("dirt", "#~.")), 2);
    assert_eq!(row.owners, [Ways, Verge, Natural]);
    assert_eq!(row.lay(Fields, &layer("pasture", "###")), 2);
    assert_eq!(row.owners, [Ways, Fields, Fields]);
    assert_eq!(row.lay(Town, &layer("grass", "~~#")), 2);
    assert_eq!(row.owners, [Ways, Croft, Town]);
    assert_eq!(row.all(|s| s.ground.clone()), ["dirt", "grass", "grass"]);
    assert_eq!(row.lay(Site, &layer("gravel", "###")), 3);
    // Cliffs and beaches are the terrain's: no field or croft takes them, a
    // road may (review 3.5-13).
    for ground in ["cliff", "sand"] {
        let mut row = Row::new(ground, &[0; 2]);
        assert_eq!(row.lay(Fields, &layer("pasture", "##")), 0);
        assert_eq!(row.lay(Town, &layer("grass", "~~")), 0);
        assert_eq!(row.lay(Ways, &layer("dirt", "#.")), 1);
        assert_eq!(row.owners, [Ways, Shore]);
    }
}

fn depth(square: &Square) -> u8 {
    square.water_depth_ft
}

/// Depths after each layer claims all of a row 1, 2 and 4 ft deep.
#[test]
fn only_shallow_water_becomes_made_ground() {
    for (owner, claims, left) in [
        (Fields, "###", [1, 2, 4]),
        (Town, "~~~", [1, 2, 4]),
        (Town, "###", [0, 2, 4]),
        (Ways, "###", [0, 0, 4]),
        (Site, "###", [0, 0, 0]),
    ] {
        let mut row = Row::new("water_shallow", &[1, 2, 4]);
        row.lay(owner, &layer("gravel", claims));
        assert_eq!(row.all(depth), left, "{owner:?} {claims}");
    }
    // Under a deck the water stays, and the rules say how deep it is.
    let mut row = Row::new("water_deep", &[6]);
    let mut bridge = layer("planks", "#");
    bridge.rules.squares[0].deck = Some(true);
    bridge.rules.squares[0].water_depth_ft = Some(3);
    row.lay(Ways, &bridge);
    let rule = &row.rules.squares[0];
    assert_eq!((rule.water_depth_ft, rule.deck), (Some(6), Some(true)));
    assert_eq!(row.all(depth), [6]);
    // A ford raises the pool it crosses to wading depth; a house above it is
    // judged by the pool (review 3.5-3).
    let mut row = Row::new("marsh", &[1]);
    let pool = row.layout.clone();
    let mut ford = layer("dirt", "#");
    ford.layout.squares[0].water_depth_ft = 2;
    row.lay(Ways, &ford);
    assert_eq!(row.lay(Town, &layer("planks", "#")), 0);
    let house = row.lay_over(Town, &layer("planks", "#"), Some(&pool));
    assert_eq!((house.unwrap(), row.all(depth)), (1, vec![0]));
}

/// A verge keeps the wood it runs through, and its rules, but not the cover
/// of trees it clears; a road replaces them (review 3.5-5). A layer sets only
/// the heights it states.
#[test]
fn a_verge_merges_with_the_ground_it_keeps() {
    let mut row = Row::new("forest_floor", &[0; 2]);
    let wood = RulesCell {
        difficult: Some(true),
        blocks_sight: Some(true),
        cover: Some(tektomancer_scene::CoverLevel::Half),
        ..RulesCell::default()
    };
    row.rules.squares = vec![wood.clone(); 2];
    let mut ways = layer("dirt", "#~");
    let paved = RulesCell {
        water_depth_ft: Some(0),
        ..RulesCell::default()
    };
    ways.rules.squares = vec![paved.clone(); 2];
    for square in &mut ways.layout.squares {
        square.elevation_ft = 40;
    }
    ways.elevation = vec![true, false];
    row.lay(Ways, &ways);
    let verge = RulesCell {
        cover: None,
        water_depth_ft: Some(0),
        ..wood
    };
    assert_eq!(row.rules.squares, [paved, verge]);
    assert_eq!(row.all(|s| s.elevation_ft), [40, 0]);
}

/// What stood on a claimed square goes with it: fences inside the new
/// ground, props, lights. A layer's own stay on its claims, but a town's boats
/// lie on open water and the roads' dressing on ground nobody claims.
#[test]
fn walls_props_and_lights_go_with_the_ground() {
    let lamp = |x: f32| LightSource {
        x,
        y: 0.5,
        radius_ft: 20,
        colour: [255; 3],
    };
    let fence = |x| wall(x, 0, EdgeAxis::Vertical);
    let barrel = |x| prop("prop.barrel", x, 0.5);
    let mut row = Row::new("grass", &[0, 0, 0, 0, 6]);
    let mut farm = layer("dirt", "####.");
    farm.layout.walls = vec![fence(1), fence(2), fence(3)];
    farm.layout.placements = vec![barrel(0.5), barrel(2.5)];
    farm.layout.lights = vec![lamp(0.5), lamp(2.5)];
    row.lay(Fields, &farm);
    let mut town = layer("planks", "..##.");
    town.layout.walls = vec![fence(2)];
    town.layout.lights = vec![lamp(1.5), lamp(3.5)];
    let (boat, reeds) = (prop("prop.rowboat", 4.5, 0.5), prop("veg.reeds", 4.5, 0.5));
    town.layout.placements = vec![boat.clone(), reeds, barrel(1.5)];
    row.lay(Town, &town);
    assert_eq!(row.layout.walls, [fence(1), fence(2)]);
    assert_eq!(row.layout.placements, [barrel(0.5), boat]);
    assert_eq!(row.layout.lights, [lamp(0.5), lamp(3.5)]);
    let mut ford = layer("dirt", ".....");
    let (post, stone) = ("prop.marker_post", "prop.milestone");
    ford.layout.placements = vec![prop(post, 4.25, 0.5), prop(stone, 1.5, 0.5)];
    row.lay(Ways, &ford);
    assert_eq!(row.layout.placements[2..], ford.layout.placements[..1]);
}

/// A road and a town that filled squares it could not solve.
#[derive(Debug)]
struct Unsure;

impl Overlays for Unsure {
    fn ways(&self, _: &OverlayCtx<'_>) -> Result<Option<OverlayLayer>, BlocksError> {
        Ok(Some(layer("dirt", "#..")))
    }

    fn town(&self, _: &OverlayCtx<'_>) -> Result<Option<OverlayLayer>, BlocksError> {
        let mut town = layer("grass", "~~#");
        town.review = vec![true; 3];
        Ok(Some(town))
    }
}

/// Marks for review count where the layer kept its claim, and a layer of
/// another size is refused.
#[test]
fn layers_report_what_they_kept() {
    let mut row = Row::new("grass", &[0; 3]);
    let base = row.layout.clone();
    let ctx = OverlayCtx {
        gsx0: 0,
        gsy0: 0,
        width: 3,
        height: 1,
        seed: 1,
        base: &base,
        library: library(),
    };
    let (rules, owners) = (&mut row.rules, &mut row.owners);
    let applied = compose_all(&ctx, &Unsure, &mut row.layout, rules, owners).unwrap();
    assert_eq!(applied.layers, ["ways", "town"]);
    assert_eq!(applied.review, [1, 2]);
    let refused = row.lay_over(Ways, &layer("dirt", "##"), None).unwrap_err();
    assert!(refused.to_string().contains("not the 3x1 window"));
}

/// Furrows stop three squares short of a beach or water and two of a house,
/// and a strip under three squares wide is grass too.
#[test]
fn ploughland_keeps_its_headlands() {
    let picture = |rows: &[&str]| {
        let (w, h) = (rows[0].len(), rows.len());
        let size = (u32::try_from(w).unwrap(), u32::try_from(h).unwrap());
        let mut layout = TacticalLayout::new("t", size.0, size.1, "farmland");
        let mut rules = RulesSidecar::empty(size.0, size.1);
        let mut owners = vec![Fields; w * h];
        for (i, c) in rows.concat().chars().enumerate() {
            let (owner, ground) = match c {
                's' => (Shore, "sand"),
                'w' => (Water, "water_shallow"),
                'h' => (Town, "planks"),
                'p' => (Fields, "pasture"),
                _ => continue,
            };
            owners[i] = owner;
            ground.clone_into(&mut layout.squares[i].ground);
        }
        let grassed = headland::apply(&mut layout, &mut rules, &owners);
        let drawn = layout.squares.iter().map(|s| match &*s.ground {
            "farmland" => 'f',
            "grass" => ',',
            "pasture" => 'p',
            _ => '#',
        });
        (grassed, drawn.collect::<String>())
    };
    let field = "sffffffffffh";
    let (grassed, drawn) = picture(&[field; 5]);
    assert_eq!((grassed, drawn), (25, "#,,,fffff,,#".repeat(5)));
    // Between two waters eight rows wide the middle two are too thin.
    let mut rib = ["ffff"; 10];
    (rib[0], rib[9]) = ("wwww", "wwww");
    assert_eq!(picture(&rib).1, format!("####{}####", ",".repeat(32)));
    assert_eq!(picture(&["wppp"; 4]), (0, "#ppp".repeat(4)));
}
