//! What the land should look like (logic/09 §ground-field, §scatter and
//! Invariants 4 and 6), whatever the digests say.

use crate::{cells, coast, forest, hillside, land, recipe9, samples, share, MID};
use std::ops::RangeInclusive;
use tektomancer::{Cell, Cover, TerrainKind};
use tektomancer_core::biome::{Frame, Lines};
use tektomancer_core::{HeightMm, RainfallMm, TempCentiC};
use tektomancer_refine::biome::{alpine, arid, coastal, craggy, marshy, snowy};
use tektomancer_refine::context::Ctx;
use tektomancer_refine::ecology::{tree, Eco};
use tektomancer_refine::terrain::land_height;
use tektomancer_refine::{refine, Block, CellKey, GridSource, Source};

const CLIFF: &[&str] = &["cliff"];
const MARSH: &[&str] = &["marsh", "reed_bed", "mud", "water_shallow"];
const ROCK: &[&str] = &["rock", "scree", "cliff"];
const SAND: &[&str] = &["sand"];
const SNOW: &[&str] = &["snow", "ice"];
const TURF: &[&str] = &["grass", "meadow"];

/// Ground that faces north at `centi` hundredths of a degree.
fn north(centi: i16) -> GridSource {
    land(|_, y, c| {
        hillside(c, -y, 46, centi);
        c.slope_milli_deg = 24_700;
    })
}

/// A 27° hillside whose own squares run near 50°.
fn steep(density: u8) -> GridSource {
    land(|x, _, c| {
        hillside(c, x, 120, 600);
        c.slope_milli_deg = 27_000;
        if density > 0 {
            forest(c, density);
        }
    })
}

/// Shares of a block under some grounds.
#[test]
fn ground_follows_climate_slope_and_water() {
    let wet = |wetness| land(move |_, _, c| c.wetness = wetness);
    let steppe = land(|_, _, c| {
        (c.rainfall, c.temperature) = (RainfallMm::new(330), TempCentiC::new(1_280));
    });
    let wood = land(|x, _, c| {
        hillside(c, x, 62, 800);
        c.slope_milli_deg = 32_000;
        forest(c, 200);
    });
    let mut south = north(-350);
    south.set_frame(Frame::new(-55, -35, 9));
    let glades = || land(|_, _, c| forest(c, 150));
    let (strand, inland) = (CellKey::new(4, 0), CellKey::new(3, 0));
    let rows: [(&str, GridSource, CellKey, &[&str], _); 18] = [
        ("saturated", wet(255), MID, MARSH, 0.7..=1.0),
        ("damp", wet(110), MID, MARSH, 0.0..=0.1),
        ("steppe", steppe, MID, &["dirt"], 0.03..=1.0),
        // Snow lies away from the sun, and none above 0 °C even in shaded
        // hollows, as the world paints it (review 3.4-9, 3.2-7).
        ("thawed", north(0), MID, SNOW, 0.0..=0.005),
        ("cool", north(-200), MID, SNOW, 0.0..=0.25),
        ("shade", north(-350), MID, SNOW, 0.15..=1.0),
        ("sun", south, MID, SNOW, 0.0..=0.1),
        ("frozen", north(-800), MID, SNOW, 0.5..=1.0),
        // A forest holds its ground (review 3.4-2), on recipe 9 also where
        // its squares run steeper than its cell.
        ("crag", steep(0), MID, ROCK, 0.6..=1.0),
        ("wood", wood, MID, ROCK, 0.0..=0.25),
        ("held", recipe9(steep(200)), MID, CLIFF, 0.0..=0.02),
        ("held, 8", steep(200), MID, ROCK, 0.5..=1.0),
        ("crag, 9", recipe9(steep(0)), MID, CLIFF, 0.05..=1.0),
        // Recipe 9 keeps the beach at the water, and opens glades to turf.
        ("strand", recipe9(coast()), strand, SAND, 0.05..=1.0),
        ("inland", recipe9(coast()), inland, SAND, 0.0..=0.02),
        ("inland, 8", coast(), inland, SAND, 0.1..=1.0),
        ("glades", recipe9(glades()), MID, TURF, 0.1..=0.6),
        ("glades, 8", glades(), MID, TURF, 0.0..=0.05),
    ];
    for (name, src, cell, grounds, expected) in rows {
        let found = share(&refine(&src, cell).unwrap(), grounds);
        assert!(expected.contains(&found), "{name}: {found:.3} {grounds:?}");
    }
}

/// Share of a block's squares under a crown, from the size of the art's.
fn canopy(b: &Block) -> f64 {
    let crowns = b.items.iter().filter_map(|i| match i.asset {
        "veg.tree_oak" | "veg.tree_elm" | "veg.tree_willow" => Some((i.x, i.y, 1.15)),
        other => other.starts_with("veg.tree_").then_some((i.x, i.y, 0.75)),
    });
    let crowns: Vec<_> = crowns.collect();
    let covered = cells(64).filter(|(x, y)| {
        let (u, v) = ((b.origin.0 + x) as f64 + 0.5, (b.origin.1 + y) as f64 + 0.5);
        crowns.iter().any(|(x, y, r)| (x - u).hypot(y - v) <= *r)
    });
    covered.count() as f64 / 4_096.0
}

/// A closed wood covers about its forest density, and trees are the species
/// of their climate and water.
#[test]
fn woods_follow_density_climate_and_water() {
    for density in [60, 130, 215] {
        let src = land(|_, _, c| forest(c, density));
        let found = canopy(&refine(&src, MID).unwrap());
        assert!(
            (found - f64::from(density) / 255.0).abs() < 0.12,
            "{density}: {found:.2}"
        );
    }
    let stand = |temp: f64, water_d: f64| Eco {
        temp,
        growth: Lines::MID.growth(temp),
        conifer: ((9.5 - temp) / 6.0).clamp(0.0, 1.0),
        wet: if water_d < 2.0 { 0.9 } else { 0.3 },
        water_d,
        ..Eco::default()
    };
    let rows: [(Eco, &[&str], RangeInclusive<usize>); 6] = [
        (stand(11.0, 40.0), &["oak", "elm"], 50..=100),
        (stand(11.0, 40.0), &["pine", "spruce"], 0..=15),
        (stand(3.5, 40.0), &["pine", "spruce"], 60..=100),
        (stand(0.0, 40.0), &["stunted", "dead"], 60..=100),
        (stand(10.0, 1.0), &["willow", "alder"], 60..=100),
        (stand(10.0, 40.0), &["willow", "alder", "stunted"], 0..=2),
    ];
    for (eco, species, expected) in rows {
        let draw = |v: i64| (v as f64 + 0.5) / 10.0;
        let trees = cells(10).map(|(r, q)| tree(&eco, true, draw(r), draw(q)).0);
        let found = trees
            .filter(|t| species.iter().any(|s| t.ends_with(s)))
            .count();
        assert!(
            expected.contains(&found),
            "{species:?} at {} °C: {found} %",
            eco.temp
        );
    }
}

/// A block's ground is at its cell's height, and it holds water where the
/// cell or a neighbour does, and nowhere else.
#[test]
fn blocks_follow_their_cells() {
    let sample = &samples()[0];
    for b in &sample.blocks {
        let cell = sample.src.cell(b.cell).unwrap();
        let near = |f: fn(&Cell) -> bool| {
            let mut around = cells(3).map(|(dx, dy)| b.cell.offset(dx - 1, dy - 1));
            around.any(|k| f(&sample.src.cell(k).unwrap()))
        };
        let shore = near(|c| c.terrain != TerrainKind::Land);
        let wet = b.depth_ft.iter().filter(|&&d| d > 0).count();
        let expected = match cell.terrain {
            TerrainKind::Sea | TerrainKind::Lake => 2_400..=4_096,
            _ if cell.watercourse_order > 0 => 64..=2_048,
            _ if shore || near(|c| c.watercourse_order > 0 || c.cover == Cover::Marsh) => 0..=2_048,
            _ => 0..=0,
        };
        assert!(expected.contains(&wet), "{:?}: {wet} wet squares", b.cell);
        if !shore && cell.watercourse_order == 0 {
            let sum: f64 = b.elevation_ft.iter().map(|&e| f64::from(e) * 0.3048).sum();
            let off = sum / 4_096.0 - f64::from(cell.height.raw()) / 1_000.0;
            let slope = f64::from(cell.slope_milli_deg) / 1_000.0;
            assert!(off.abs() < 2.5 + 0.15 * slope, "{:?}: {off:.1} m", b.cell);
        }
    }
}

/// No grid shows in the ground: of an even field, a sixth of the gradients
/// lies within 7.5° of an axis, and borders run east as often as south.
#[test]
fn nothing_follows_the_grid() {
    let src = land(|_, _, c| {
        (c.cover, c.slope_milli_deg) = (Cover::Rock, 12_000);
    });
    let ctx = Ctx::gather(&src, MID).unwrap();
    let height = |u, v| land_height(&ctx, u, v);
    let (mut axis, mut all) = (0.0, 0.0);
    for (i, j) in cells(160) {
        let (u, v) = (256.0 + i as f64 * 0.61, 256.0 + j as f64 * 0.57);
        let dx = (height(u + 0.05, v) - height(u - 0.05, v)).abs();
        let dy = (height(u, v + 0.05) - height(u, v - 0.05)).abs();
        let steep = dx.hypot(dy);
        all += steep;
        let along = dx.max(dy) > 0.991_444_9 * steep;
        axis += f64::from(u8::from(along)) * steep;
    }
    assert!((axis / all - 1.0 / 6.0).abs() < 0.03, "{:.3}", axis / all);
    // Half the ground under snow gives long borders.
    let snow = land(|_, _, c| c.temperature = TempCentiC::new(-550));
    let (mut east, mut south) = (0, 0);
    for x in 3..6 {
        let ground = refine(&snow, CellKey::new(x, 4)).unwrap().ground;
        east += (0..4_095)
            .filter(|i| i % 64 < 63 && ground[*i] != ground[i + 1])
            .count();
        south += (0..4_032).filter(|i| ground[*i] != ground[i + 64]).count();
    }
    let ratio = f64::from(u32::try_from(east).unwrap()) / f64::from(u32::try_from(south).unwrap());
    assert!((0.85..1.18).contains(&ratio), "{ratio:.2}");
}

/// The biome signals' ramps (the table in logic/09 §ground-field): each cell
/// is at its start, middle or end.
#[test]
fn signals_ramp_as_documented() {
    let mild = land(|_, _, _| {}).cell(MID).unwrap();
    let with = |f: &dyn Fn(&mut Cell)| {
        let mut c = mild;
        f(&mut c);
        c
    };
    let warm = |t| with(&|c| c.temperature = TempCentiC::new(t));
    let wet = |w, s| with(&|c| (c.wetness, c.slope_milli_deg) = (w, s));
    // At 10 °C the air can take 300 + 35 × 10 = 650 mm.
    let rain = |mm| with(&|c| c.rainfall = RainfallMm::new(mm));
    let high = |mm| with(&|c| c.height = HeightMm::new(mm));
    let mid = Lines::MID;
    for (name, found) in [
        ("marshy", [127, 153, 179].map(|w| marshy(&wet(w, 0)))),
        ("flat", [12_000, 8_000, 4_000].map(|s| marshy(&wet(255, s)))),
        ("arid", [488, 357, 227].map(|mm| arid(&rain(mm)))),
        ("snowy", [-400, -550, -700].map(|t| snowy(&warm(t), mid))),
        ("alpine", [400, 150, -100].map(|t| alpine(&warm(t), mid))),
        ("coastal", [600, 310, 20].map(|mm| coastal(&high(mm)))),
        (
            "craggy",
            [18_000, 27_000, 36_000].map(|s| craggy(&wet(0, s), mid)),
        ),
    ] {
        let off = |(f, want): (&f64, f64)| (f - want).abs();
        let near = found.iter().zip([0.0, 0.5, 1.0]).all(|p| off(p) < 0.02);
        assert!(near, "{name}: {found:?}");
    }
    // A world without a rainfall layer is unknown, not desert; the sea has
    // no signal.
    let sea = with(&|c| (c.terrain, c.wetness) = (TerrainKind::Sea, 255));
    let none = [
        arid(&rain(0)),
        marshy(&sea),
        coastal(&sea),
        craggy(&sea, mid),
    ];
    assert_eq!(none, [0.0; 4]);
}
