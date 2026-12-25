use crate::{area_dir, saved, write_objects};
use std::path::Path;
use tektomancer::{AreaObjects, LoadError, Manifest, World, FINE_TERRAIN_LATEST_RECIPE_VERSION};
use tektomancer_core::hydrology::{
    AnnualCatchment, BasinId, CatchmentId, ChannelEdge, GlobalReach,
};
use tektomancer_core::hydrology::{CrossingId, GlobalLake, Litres, ReachId, ReceivingAccount};
use tektomancer_core::hydrology::{SharedCrossing, SpillConnection};
use tektomancer_core::{DischargeMilli, FineTerrainDescriptor, GlobalCell, HeightMm};

fn edit(dir: &Path, change: impl FnOnce(&mut Manifest)) {
    let mut manifest = tektomancer_core::read_manifest(dir).unwrap();
    change(&mut manifest);
    tektomancer_core::write_manifest(dir, &manifest).unwrap();
}

/// Loading reads the manifest only; an area is read when asked for, once.
#[test]
fn areas_load_on_demand_and_once() {
    let dir = saved(2, 1);
    // Worlds from before 1.0 still hold a `blocks` folder.
    std::fs::create_dir(dir.join("blocks")).unwrap();
    std::fs::remove_file(area_dir(&dir, 1, 0).join("cells.bin")).unwrap();
    let world = World::load(&dir).unwrap();
    assert_eq!(world.area_coords().collect::<Vec<_>>(), [(0, 0), (1, 0)]);
    std::thread::scope(|threads| {
        let [a, b] = [(); 2].map(|()| threads.spawn(|| world.area(0, 0).unwrap()));
        assert!(std::ptr::eq(a.join().unwrap(), b.join().unwrap()));
    });
    std::fs::remove_file(area_dir(&dir, 0, 0).join("cells.bin")).unwrap();
    let cell = world.area(0, 0).unwrap().cell(511, 511).unwrap();
    assert_eq!(cell.height, HeightMm::new(100_000 + 511 * (17 + 29 + 511)));
    // An owned read goes to the disk every time.
    world.read_area(0, 0).unwrap_err();
    let missing = world.area(1, 0).unwrap_err().to_string();
    let path = area_dir(&dir, 1, 0).join("cells.bin");
    assert!(missing.contains(&path.display().to_string()), "{missing}");
    for (x, y) in [(-1, 0), (2, 0), (0, 1)] {
        let outside = world.area(x, y).unwrap_err();
        assert!(matches!(
            outside,
            LoadError::OutOfRange { what: "area", .. }
        ));
    }
    assert!(world.area(0, 0).unwrap().cell(512, 0).is_err());
}

#[test]
fn an_unfinished_or_impossible_world_is_refused() {
    let recipe = |recipe_version| {
        let attempt = 0;
        Some(FineTerrainDescriptor {
            recipe_version,
            attempt,
        })
    };
    let changes: [&dyn Fn(&mut Manifest); 3] = [
        &|m| m.areas_wide = i32::MAX,
        &|m| m.fine_terrain = recipe(0),
        &|m| m.fine_terrain = recipe(FINE_TERRAIN_LATEST_RECIPE_VERSION + 1),
    ];
    for change in changes {
        let dir = saved(1, 1);
        edit(&dir, change);
        let refused = World::load(&dir);
        assert!(matches!(refused, Err(LoadError::ManifestUnreadable { .. })));
    }
    let dir = saved(1, 1);
    std::fs::remove_file(dir.join("world.json")).unwrap();
    let refused = World::load(&dir).unwrap_err().to_string();
    assert!(refused.contains("did not finish"), "{refused}");
}

/// A world that declares fine terrain never falls back to its 100 m heights.
#[test]
fn declared_fine_terrain_must_be_readable() {
    let dir = saved(1, 1);
    assert!(World::load(&dir)
        .unwrap()
        .fine_terrain(1 << 20)
        .unwrap()
        .is_none());
    edit(&dir, |m| {
        let (recipe_version, attempt) = (1, 0);
        m.fine_terrain = Some(FineTerrainDescriptor {
            recipe_version,
            attempt,
        });
    });
    let world = World::load(&dir).unwrap();
    let unreadable = || matches!(world.fine_terrain(1 << 20), Err(LoadError::Corrupt { .. }));
    assert!(unreadable());
    let path = dir.join(tektomancer_core::FINE_TERRAIN_PATH);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "damaged").unwrap();
    assert!(unreadable());
}

/// A layer longer than its format allows is refused before it is read.
#[test]
fn an_oversized_layer_is_refused() {
    let dir = saved(1, 1);
    let path = area_dir(&dir, 0, 0).join("cells.bin");
    let length = std::fs::metadata(&path).unwrap().len();
    let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.set_len(length + 1).unwrap();
    let refused = World::load(&dir).unwrap().read_area(0, 0).unwrap_err();
    assert!(format!("{refused:?}").contains("saved layer byte limit"));
}

fn at(x: u32, y: u32) -> GlobalCell {
    GlobalCell { x, y }
}

/// Everything saved with an area must lie in the world the manifest
/// describes: here 1,024 × 2,048 cells.
#[test]
fn saved_water_cannot_leave_the_world() {
    let catchment = AnnualCatchment {
        catchment: CatchmentId(1),
        terminal: at(0, 0),
        contributing_cells: 1,
        basin: None,
        representative_lake: None,
        potential_spill: None,
        receiving: ReceivingAccount::Sea,
    };
    let reach = |from, to| GlobalReach {
        id: ReachId::from_step(from, to).unwrap(),
        from,
        to,
        receiving: ReceivingAccount::Sea,
        catchment: catchment.catchment,
        drainage_cells: 1,
        annual_volume: Litres(40 * 31_536_000),
        mean_discharge: DischargeMilli::new(40),
    };
    let inside = reach(at(20, 20), at(21, 20));
    let with_reach = |reach: GlobalReach| {
        let mut objects = AreaObjects::empty();
        objects.global.catchments.push(catchment.clone());
        objects.global.reaches.push(reach);
        objects
    };
    let with_catchment = |catchment| {
        let mut objects = AreaObjects::empty();
        objects.global.catchments.push(catchment);
        objects
    };
    // Water leaves the world only over its last row or column.
    let spill = |from| SpillConnection {
        from,
        to: None,
        sill: HeightMm::new(1),
        receiving: ReceivingAccount::DomainExport,
    };
    let lake = |outlet| {
        let mut objects = AreaObjects::empty();
        objects.global.lakes.push(GlobalLake {
            basin: BasinId(1),
            surface: HeightMm::new(1),
            deepest_bed: HeightMm::new(0),
            submerged_cells: 1,
            outlet: Some(outlet),
            annual_outflow: Litres(1),
            mean_outflow: DischargeMilli::new(0),
        });
        objects
    };
    let mut crossing = with_reach(inside.clone());
    crossing.global.crossings.push(SharedCrossing {
        id: CrossingId {
            low: at(1023, 20),
            high: at(1024, 20),
        },
        from: at(1023, 20),
        to: at(1024, 20),
        reach: inside.id,
        catchment: catchment.catchment,
        drainage_cells: 1,
        annual_volume: inside.annual_volume,
        mean_discharge: inside.mean_discharge,
        receiving: ReceivingAccount::Sea,
    });
    let mut channel = AreaObjects::empty();
    channel.channel_edges.push(ChannelEdge {
        from: at(1023, 1),
        to: at(1024, 1),
        from_width_dm: 8,
        to_width_dm: 8,
        discharge: DischargeMilli::new(40),
    });
    let next_reach = ReachId::from_step(at(1024, 0), at(1025, 0)).unwrap();
    let export = ReceivingAccount::DomainExport;
    let bad = [
        with_catchment(AnnualCatchment {
            terminal: at(1024, 0),
            ..catchment.clone()
        }),
        with_catchment(AnnualCatchment {
            basin: Some(BasinId(1)),
            potential_spill: Some(spill(at(20, 20))),
            receiving: export,
            ..catchment.clone()
        }),
        with_reach(reach(at(1023, 20), at(1024, 20))),
        with_reach(GlobalReach {
            receiving: ReceivingAccount::Reach(next_reach),
            ..inside.clone()
        }),
        with_reach(GlobalReach {
            id: ReachId::point(at(20, 20)).unwrap(),
            to: at(20, 20),
            receiving: export,
            ..inside.clone()
        }),
        lake(spill(at(20, 20))),
        lake(spill(at(20, 2048))),
        lake(SpillConnection {
            to: Some(at(1024, 20)),
            receiving: ReceivingAccount::Sea,
            ..spill(at(1023, 20))
        }),
        crossing,
        channel,
    ];
    let dir = saved(2, 4);
    let world = World::load(&dir).unwrap();
    let read = |objects: &AreaObjects| {
        write_objects(&dir, 0, 0, objects);
        world.read_area(0, 0)
    };
    for objects in &bad {
        let refused = read(objects);
        assert!(
            matches!(refused, Err(LoadError::Corrupt { .. })),
            "{objects:?}"
        );
    }
    read(&with_reach(inside.clone())).unwrap();
    read(&lake(spill(at(1023, 2047)))).unwrap();
}
