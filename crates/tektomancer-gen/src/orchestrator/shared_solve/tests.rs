use super::*;
use crate::formation::water::{Delta, DolineSite, Sink, SinkKind, WaterFeatures};
use crate::hydrology::{
    annual::LeafNet, area_output::compose_recipe, final_index, final_index::FinalIndex,
    routing::CellIndex, routing::RoutingStore,
};
use crate::orchestrator::final_writes::{write_area, AreaForms, FinalWrites};
use crate::orchestrator::generation_limits::{admit, GenerationAdmission};
use crate::orchestrator::{
    fine_source::FINE_SPACING_UM, global_output, publication::WorldOutput, tests::fixtures::*,
    HydrologyLimits,
};
use crate::{golden, temp::Temp};
use tektomancer_core::water::{AreaWater, LakeOrigin::*};
use tektomancer_core::{formats::water::decode_water, AreaCoord, ClimateRegime, HeightMm};

/// The smallest world and all that went into it.
struct Solved {
    dir: Temp,
    output: WorldOutput,
    admitted: GenerationAdmission,
    tiles: PreparedReader,
    grid: ContinentGrid,
    climate: ContinentClimate,
    shared: SharedArtifacts,
    index: FinalIndex,
}

/// Solves `cell`s within their admission, under the rules of `recipe`.
fn solve(recipe: u16, cell: impl Fn(u32, u32) -> Cell) -> Solved {
    let (dir, config) = (Temp::new(), world(64, 64));
    let output = WorldOutput::begin(&dir).unwrap();
    let mut limits = HydrologyLimits::default();
    (limits.max_closed_leaves, limits.max_bands) = (32, 1_024);
    let admitted = admit(config, output.scratch(), limits).unwrap();
    let [prepared, stages] = ["prepared", "solve"].map(|stage| output.scratch().join(stage));
    fs::create_dir(&prepared).unwrap();
    fs::create_dir(&stages).unwrap();
    let mut tiles = tiles(&prepared, admitted.prepared, cell);
    let grid = ContinentGrid::from_heights(64, 64, vec![0; 64 * 64]).unwrap();
    let climate = ContinentClimate {
        temperature: vec![1_000; 64 * 64],
        rainfall: vec![100; 64 * 64],
        regime: vec![ClimateRegime::Temperate; 64 * 64],
        ocean: vec![true; 64 * 64],
        ocean_distance_km: vec![0; 64 * 64],
    };
    let (shared, rules) = (admitted.shared, SolvePhysics::for_recipe(recipe));
    let shared = solve_with(&mut tiles, &grid, &climate, config, &stages, shared, rules);
    let mut shared = shared.unwrap();
    let (nodes, leaves) = (&shared.nodes, &shared.solution.leaf_net);
    let (domain, limits) = (admitted.domain.hydrology(), admitted.index);
    let (routing, flow) = (&mut shared.routing, &mut shared.flow);
    let index = final_index::build(routing, flow, domain, nodes, leaves, limits).unwrap();
    Solved {
        dir,
        output,
        admitted,
        tiles,
        grid,
        climate,
        shared,
        index,
    }
}

/// Islands in a shallow sea: an arid and a humid bowl with a 20 m rim, two
/// pits behind a 9 m rim with a 5 m sill between them, a valley across the
/// border of the exported area, one that leaves the world, and an islet west
/// of it that a scan by rows reaches later.
fn islands(x: u32, y: u32) -> Cell {
    let ring = |cx: u32, cy: u32| x.abs_diff(cx).max(y.abs_diff(cy)) as usize;
    let metres = |height: i32, rain| (height * 1_000, rain, 1_000);
    let bowl = [1, 2, 3, 4, 20, 20, 20];
    if let Some(height) = bowl.get(ring(14, 14)) {
        return (height * 1_000, 1_000, 2_800);
    }
    if let Some(&height) = bowl.get(ring(44, 14)) {
        return metres(height, 2_000);
    }
    let pits = [1, 3, 5, 5, 9].get(ring(97, 14).min(ring(103, 14)));
    if let Some(height) = pits {
        return metres(height + i32::from(x > 100), 60_000);
    }
    for (x0, y0, length) in [(500, 33, 25), (512, 600, 128), (10, 615, 1)] {
        if (x0..x0 + length).contains(&x) && y.abs_diff(y0) < 4 {
            let slope = 5 + x0 + length - x + 2 * y.abs_diff(y0);
            return metres(i32::try_from(slope).unwrap(), 60_000);
        }
    }
    (-1_000, 500, 1_000)
}

/// What formation would have left on those islands.
fn formed() -> WaterFeatures {
    const CELL: i64 = 100_000_000;
    let sinks = [
        (14, 14, 10, SinkKind::AridTerminal),
        (15, 14, 1, SinkKind::Karst),
        (44, 14, 10, SinkKind::AridTerminal),
        // Two cells wide, and one more to the lake that begins at 94.
        (91, 14, 2, SinkKind::Glacial),
        // In another area.
        (526, 526, 10, SinkKind::Glacial),
        (556, 526, 10, SinkKind::Oxbow),
    ];
    let sinks = sinks.map(|(x, y, cells, kind)| Sink {
        x_um: x * CELL,
        y_um: y * CELL,
        radius_um: cells * CELL,
        kind,
    });
    let border = 512 * CELL - CELL / 2;
    let deltas = [border - 1, border].map(|x_um| Delta {
        apex_um: (x_um, 33 * CELL - CELL / 2),
        radius_m: 3_000,
        catchment_km2: 1_200,
    });
    let dolines = [(500, 30), (14, 14), (512, 30)].map(|(x, y)| DolineSite {
        x_um: x * CELL,
        y_um: y * CELL,
        radius_mm: 45_678,
        depth_mm: 9_999,
    });
    let pans = [(11, 1), (12, 0), (14, 0), (16, 0), (17, 1), (18, 1)];
    let mut features = WaterFeatures {
        sinks: sinks.to_vec(),
        braided_cells: (505..512).map(|x| (x, 33, 400)).collect(),
        deltas: deltas.to_vec(),
        dolines: dolines.to_vec(),
        pan_cells: pans.map(|(x, kind)| (x, 14, kind)).to_vec(),
        ..WaterFeatures::default()
    };
    features.index();
    features
}

/// Every litre is accounted for (logic/02 Invariants), an arid lake stands
/// below its rim, a humid one spills over it, and drowned pits share one.
#[test]
fn a_world_of_islands_keeps_its_water() {
    let mut solved = solve(9, islands);
    let (shared, index, dir) = (&mut solved.shared, &solved.index, &solved.dir);
    let lakes = shared.lakes.iter();
    let lakes = lakes.map(|l| (l.surface.raw(), l.submerged_cells, l.annual_outflow.0 > 0));
    assert!(lakes.eq([(3_000, 9, false), (20_000, 49, true), (9_000, 91, true)]));
    let b = shared.balance;
    let rain = b.land_precipitation.0 + b.lake_precipitation.0;
    let lost = b.land_loss.0 + b.lake_evaporation.0 + b.marginal_evaporation.0;
    assert_eq!(rain, lost + b.sea_outflow.0 + b.domain_outflow.0);
    let land = (0..640 * 640).filter(|i| islands(i % 640, i / 640).0 > 0);
    let drained: u32 = index.catchments.iter().map(|c| c.contributing_cells).sum();
    assert_eq!(drained as usize, land.count());

    let mut writes = FinalWrites {
        bytes: 0,
        operations: 0,
        byte_limit: u128::MAX,
        operation_limit: u128::MAX,
    };
    writes.global(shared, index).unwrap();
    let tables = global_output::write(&solved.output, shared, index).unwrap();
    let file = |name: String| (name.clone(), fs::read(dir.join(name)).unwrap());
    let names = "basins children lakes reaches crossings catchments metadata";
    let names = names.split(' ').map(|name| format!("hydrology/{name}.bin"));
    let mut files: Vec<_> = names.map(file).collect();
    // The two children are also read back from their private table.
    let stored: usize = files.iter().map(|file| file.1.len()).sum();
    assert_eq!(writes.bytes, stored as u128 + 2 * 8);
    let rows = tables.basin_count + 2 + tables.lake_count + tables.reach_count;
    let rows = rows + tables.crossing_count + tables.catchment_count + 1;
    assert_eq!(writes.operations, u128::from(rows) + 2 + 64);

    let area = AreaCoord::new(0, 0);
    let (tile, limits) = (solved.tiles.tile(area).unwrap(), solved.admitted.area);
    let (routing, flow, lakes) = (&mut shared.routing, &mut shared.flow, &shared.lakes);
    let composed = compose_recipe(tile, routing, flow, index, lakes, limits, 9);
    let (cells, objects) = composed.unwrap();
    write_area(area, &cells, &objects, &solved.output, &mut writes).unwrap();
    fs::create_dir(dir.join("terrain")).unwrap();
    let fine = dir.join(tektomancer_core::FINE_TERRAIN_PATH);
    let height = |x, y| i32::try_from((7 * x + 13 * y) % 101).unwrap();
    terrain(&fine, [0, 0], FINE_SPACING_UM, [1_400, 320], height);
    let features = formed();
    let mut forms = AreaForms::open(&features, 9, dir).unwrap();
    forms.add(area, &cells, &objects, lakes);
    // The same lakes again, as if they reached into another area.
    forms.add(AreaCoord::new(1, 1), &cells, &objects, lakes);
    forms.write(&solved.output, &mut writes).unwrap();
    let names = ["00_00/cells", "00_00/objects", "00_00/water", "01_01/water"];
    files.extend(names.map(|name| file(format!("areas/{name}.bin"))));
    // An arid basin that spills is a tectonic lake. A lake without a sink
    // takes the origin found in another area, and an arid one always does.
    let [here, there] = [9, 10].map(|file| decode_water(&files[file].1, "").unwrap());
    let origins = |water: &AreaWater| water.lakes.iter().map(|l| l.origin).collect::<Vec<_>>();
    assert_eq!(origins(&here), [AridTerminal, Tectonic, Glacial]);
    assert_eq!(origins(&there), [AridTerminal, Oxbow, Glacial]);
    // Its lake lies in the pan, not under it.
    let pans = here.pans.iter().map(|pan| (pan.x0, pan.len));
    assert!(pans.eq([(11, 1), (12, 1), (16, 1), (17, 2)]));
    golden::check("orch_islands", files);
    damaged_tables_are_refused(&mut solved);
    damaged_routes_are_refused(&mut solved);
    a_refused_solve_creates_no_stage(&mut solved);
}

/// Saved tables come only from hierarchy files that agree with the solution.
fn damaged_tables_are_refused(solved: &mut Solved) {
    let path = solved.output.scratch().join("solve/hierarchy");
    let path = path.join(child_links::CHILD_FILE);
    let (children, nodes) = (fs::read(&path).unwrap(), solved.shared.nodes.clone());
    let mut refused = |change: &dyn Fn(&mut Vec<AnnualNode>, &mut FinalIndex)| {
        let Solved { shared, index, .. } = &mut *solved;
        change(&mut shared.nodes, index);
        let dir = Temp::new();
        let output = WorldOutput::begin(&dir).unwrap();
        global_output::write(&output, shared, index).unwrap_err();
        assert!(!dir.join("hydrology/metadata.bin").exists());
        shared.nodes.clone_from(&nodes);
    };
    refused(&|nodes, _| nodes.truncate(1));
    refused(&|nodes, _| nodes[0].parent = Some(nodes[1].id));
    refused(&|nodes, _| nodes[0].floor = HeightMm::new(0));
    refused(&|nodes, _| nodes[0].spill = None);
    refused(&|nodes, _| nodes[0].children = 0..1);
    let swapped = [&children[8..], &children[..8]].concat();
    let short = children[..8].to_vec();
    for damaged in flipped(&children, 0..16).chain([swapped, short]) {
        fs::write(&path, damaged).unwrap();
        refused(&|_, _| ());
    }
    fs::write(&path, children).unwrap();
    refused(&|_, index| index.domain.width_cells += 1);
}

/// The annual source reads on past neither damaged routes nor leaves that do
/// not match them, and reads each cell once, in order, for one purpose.
fn damaged_routes_are_refused(solved: &mut Solved) {
    const LAKE: usize = 14 * 640 + 14;
    let (tiles, routing) = (&mut solved.tiles, &mut solved.shared.routing);
    let (grid, climate) = (&solved.grid, &solved.climate);
    let (config, limits) = (world(64, 64), solved.admitted.shared.source);
    let mut read = |routing: &mut DiskRoutingStore, leaves: &[LeafNet]| {
        let mut source = AnnualSource::new(tiles, grid, climate, config, limits).unwrap();
        let mut cells = routing.extent().indices().take(LAKE + 2);
        let read = cells.try_for_each(|at| source.fine_cell(routing, at, leaves).map(drop));
        assert!(source.finish().is_err());
        read
    };
    let leaves = &solved.shared.solution.leaf_net;
    read(routing, leaves).unwrap();
    let path = solved.output.scratch().join("solve/routing/routing.pages");
    let intact = fs::read(&path).unwrap();
    // Owner, receiver and sea of the first cell and of the arid lake, whose
    // height is also in the tiles, and the owner of the cell beside it.
    let at = |cell: usize, byte| 32 + 16 * cell + byte;
    let routes = (at(0, 8)..at(0, 14)).chain(at(LAKE, 8)..at(LAKE, 14));
    let bytes = routes.chain([at(LAKE, 0), at(LAKE, 3), at(LAKE + 1, 8)]);
    for damaged in flipped(&intact, bytes) {
        fs::write(&path, damaged).unwrap();
        routing.flush().unwrap();
        assert!(read(routing, leaves).is_err());
    }
    fs::write(&path, intact).unwrap();
    routing.flush().unwrap();
    assert!(refusal(read(routing, &leaves[1..])).ends_with("missing final leaf"));
    let [first, second] = [0, 1].map(|raw| CellIndex::new(raw, routing.extent()).unwrap());
    let changes: [fn(&mut Vec<LeafNet>); 4] = [
        |l| l.swap(0, 1),
        |l| l[0].surface = None,
        |l| l[0].lake = None,
        |l| l[0].account = l[1].leaf,
    ];
    for change in changes {
        let mut leaves = leaves.clone();
        change(&mut leaves);
        let mut source = AnnualSource::new(tiles, grid, climate, config, limits).unwrap();
        let refused = source.fine_cell(routing, first, &leaves);
        assert!(refusal(refused).ends_with("leaf order or level"));
    }
    let mut late = AnnualSource::new(tiles, grid, climate, config, limits).unwrap();
    assert!(late.cell(routing, second).is_err() && late.cell(routing, first).is_err());
    let mut mixed = AnnualSource::new(tiles, grid, climate, config, limits).unwrap();
    mixed.cell(routing, first).unwrap();
    assert!(refusal(mixed.fine_cell(routing, second, leaves)).contains("mixed"));
    assert!(mixed.cell(routing, second).is_err());
    let [mut ram, mut work] = [limits; 2];
    (ram.ram_bytes, work.operations) = (0, 0);
    assert!(AnnualSource::new(tiles, grid, climate, config, ram).is_err());
    assert!(AnnualSource::new(tiles, grid, climate, config, work).is_err());
}

/// Nor does one continue in the directory of an earlier solve.
fn a_refused_solve_creates_no_stage(solved: &mut Solved) {
    let (tiles, admitted) = (&mut solved.tiles, solved.admitted.shared);
    let [old, new] = ["solve", "fresh"].map(|name| solved.output.scratch().join(name));
    fs::create_dir(&new).unwrap();
    let mut solve = |config, stages: &Path, limits| {
        let (grid, climate, rules) = (&solved.grid, &solved.climate, SolvePhysics::default());
        refusal(solve_with(tiles, grid, climate, config, stages, limits, rules).map(drop))
    };
    let short: [fn(&mut SharedLimits); 4] = [
        |l| l.bridge.ram_bytes -= 1,
        |l| l.source.ram_bytes -= 1,
        |l| l.source.operations -= 1,
        |l| l.mst.ram_bytes = u64::MAX,
    ];
    for change in short {
        let mut limits = admitted;
        change(&mut limits);
        assert!(solve(world(64, 64), &new, limits).starts_with("shared solve exceeded"));
    }
    assert!(solve(world(64, 65), &new, admitted).ends_with("prepared request"));
    assert_eq!(fs::read_dir(&new).unwrap().count(), 0);
    assert!(solve(world(64, 64), &old, admitted).contains("exists"));
}
