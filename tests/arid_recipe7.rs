//! An arid basin from the world to the battle map: in the subtropics the rift
//! basin of MICRO seed 74 holds a terminal salt lake on a pan of crust and
//! mudflat (recipe 7, logic/02 §world-water arid basins).
use crate::{golden, temp};
use std::collections::BTreeSet;
use std::sync::Arc;
use tektomancer::{FineDeliveryLimits, GenerateConfig, LatitudeBand, World};
use tektomancer_core::water::{LakeOrigin, PanKind};
use tektomancer_midzoom::{water_mask, Pyramid, ReliefWorld};
use tektomancer_refine::{refine_block, CellKey};

#[test]
fn a_subtropical_rift_holds_a_salt_lake_on_a_pan() {
    let dir = temp::Temp::new();
    let at = dir.join("world");
    let size = GenerateConfig::MICRO.size_km();
    let config = GenerateConfig::new(size, LatitudeBand::new(15, 35), 15).unwrap();
    let limits = FineDeliveryLimits::default();
    tektomancer::generate_from_fine_recipe(74, config, &at, limits, 7).unwrap();
    let world = Arc::new(World::load(&at).unwrap());
    let (mut lake, mut crust, mut mud) = (BTreeSet::new(), Vec::new(), Vec::new());
    for (ax, ay) in world.area_coords() {
        let area = world.read_area(ax, ay).unwrap();
        let cell = |x: u16, y: u16| {
            let at = |area: i32, v: u16| i64::from(area) * 512 + i64::from(v);
            CellKey::new(at(ax, x), at(ay, y))
        };
        let water = area.water().unwrap();
        for (form, body) in water.lakes.iter().zip(area.lakes()) {
            assert_eq!(form.saline, form.terminal);
            assert_eq!(form.origin == LakeOrigin::AridTerminal, form.terminal);
            if form.saline {
                lake.extend(body.cells.iter().map(|c| cell(c.x(), c.y())));
            }
        }
        for run in &water.pans {
            let pan = match run.kind {
                PanKind::SaltCrust => &mut crust,
                PanKind::Mudflat => &mut mud,
            };
            pan.extend((run.x0..run.x0 + run.len).map(|x| cell(x, run.y)));
        }
    }
    // At least 10 km² of lake and of crust.
    let cells = (lake.len(), crust.len(), mud.len());
    assert!(
        cells.0 >= 1_000 && cells.1 >= 1_000 && cells.2 >= 200,
        "{cells:?}"
    );

    // Relief and battle map draw the same shore, and the pan is dry ground.
    let beside = |c: &CellKey| [(1, 0), (0, 1)].map(|(dx, dy)| c.offset(dx, dy));
    let shore: Vec<_> = lake
        .iter()
        .filter(|c| !beside(c).iter().all(|n| lake.contains(n)))
        .collect();
    let picks = [
        ("shore", *shore[shore.len() / 3]),
        ("shore", *shore[shore.len() / 2]),
        ("salt_crust", crust[crust.len() / 2]),
        ("mudflat", mud[mud.len() / 2]),
    ];
    let relief = ReliefWorld::new(Arc::clone(&world)).unwrap();
    let pyramid = Pyramid {
        max_zoom: 4,
        areas_wide: 2,
        areas_high: 4,
    };
    let mut cases = Vec::new();
    for (ground, cell) in picks {
        let map = refine_block(relief.water_source(), cell).unwrap();
        let wet: Vec<_> = map
            .layout
            .squares
            .iter()
            .map(|s| s.water_depth_ft > 0)
            .collect();
        let corner = (cell.x * 64, cell.y * 64);
        let mask = water_mask(&relief, &pyramid, 9, corner, (64, 64)).unwrap();
        assert!(mask == wet, "{cell:?}");
        let mut squares = map.layout.squares.iter();
        let found = squares.any(|s| s.ground == ground && s.water_depth_ft == 0);
        assert_eq!(found, ground != "shore", "{cell:?}");
        assert!(ground != "shore" || wet.contains(&true), "{cell:?}");
        let json = serde_json::to_vec(&(&map.layout, &map.rules)).unwrap();
        cases.push((format!("{ground} {},{}", cell.x, cell.y), json));
    }
    golden::check("arid", cases);
}
