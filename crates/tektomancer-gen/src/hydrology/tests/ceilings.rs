//! Every declared ceiling is exact and names what it refuses (logic/02
//! §Invariants: limits refuse with typed errors, they never trim).
use super::*;

/// Thirty-six pits beside the sea, wet in the west and arid in the east, so
/// that runs are merged and rows leave their first page.
fn pitted() -> World {
    let mut world = World::sea(14, 13, 16_000, 9);
    for (i, bed) in world.bed.iter_mut().enumerate() {
        let (x, y, rough) = (i % 14, i / 14, (i * 7 % 31) as i32);
        *bed = match x {
            13 => 0,
            _ if x % 2 == 1 && y % 2 == 1 => 1 + rough,
            _ => 40 + rough,
        };
        if x > 6 {
            world.evaporation[i] = 9_000_000;
        }
    }
    world.physics = SolvePhysics::for_recipe(9);
    world
}

macro_rules! ceilings {
    ($($($field:tt).+: $least:literal $why:literal;)+) => {
        [$((
            stringify!($($field).+),
            (|c, n| c.$($field).+ = n.into()) as fn(&mut Caps, u64),
            $least,
            $why,
        )),+]
    };
}

/// One less than each number is refused for the reason beside it; the number
/// itself is not. The last row of a ceiling is the least that admits the world.
#[test]
fn every_ceiling_is_exact() {
    let world = pitted();
    let table = ceilings! {
        ocean.reads: 293 "ocean work reservation exhausted";
        ocean.marks: 13 "ocean work reservation exhausted";
        ocean.tape_operations: 26 "ocean work reservation exhausted";
        routing.cell_reads: 5_214 "physical routing work reservation exhausted";
        routing.cell_writes: 533 "physical routing work reservation exhausted";
        routing.tape_reads: 858 "physical routing work reservation exhausted";
        routing.tape_writes: 520 "physical routing work reservation exhausted";
        mst.max_leaves: 36 "MST closed leaves 36 exceed limit 35";
        mst.ram_bytes: 91_616 "MST exceeded RAM bytes";
        mst.scratch_bytes: 8_256 "MST exceeded scratch bytes";
        mst.io_bytes: 8_320 "MST exceeded sort I/O reservation";
        mst.io_bytes: 14_400 "MST exceeded known minimum I/O reservation";
        mst.io_bytes: 22_656 "MST exceeded I/O bytes";
        mst.io_operations: 200 "MST exceeded sort I/O reservation";
        mst.io_operations: 220 "MST exceeded known minimum I/O reservation";
        mst.io_operations: 227 "MST exceeded I/O operations";
        mst.cache_pages: 1 "MST exceeded cache pages";
        mst.sort_buffer_records: 1 "invalid accepted-edge input: zero run buffer";
        mst.slot_reads: 17_133 "MST exceeded slot reads";
        mst.slot_writes: 315 "MST exceeded slot writes";
        mst.comparisons: 756 "MST exceeded sort comparison reservation";
        mst.comparisons: 15_023 "MST exceeded key comparisons";
        mst.routing_reads: 182 "MST exceeded routing reads";
        mst.routing_reads: 364 "MST exceeded minimum indexing reads";
        mst.routing_reads: 4_660 "MST exceeded saddle scan";
        mst.scan_candidates: 1_083 "MST exceeded saddle scan";
        replay.ram_bytes: 8_373 "accepted-edge resource limit: replay RAM";
        replay.io_bytes: 1_184 "accepted-edge resource limit: replay I/O bytes";
        replay.io_operations: 4 "accepted-edge resource limit: replay I/O operations";
        replay.comparisons: 35 "accepted-edge resource limit: replay comparisons";
        disk.cache_bytes: 18_240 "hierarchy scratch exceeded cache/path bytes";
        disk.scratch_bytes: 19_956 "hierarchy scratch exceeded scratch bytes";
        disk.io_bytes: 12_544 "hierarchy scratch exceeded initial I/O bytes";
        disk.io_bytes: 2_678_344 "hierarchy scratch exceeded I/O bytes";
        disk.io_operations: 14 "hierarchy scratch exceeded initial I/O operations";
        disk.io_operations: 3_014 "hierarchy scratch exceeded I/O operations";
        basins.leaves: 36 "hierarchy work reservation exhausted";
        basins.store_operations: 3_728 "hierarchy work reservation exhausted";
        breakpoints: 15 "spill binding exceeded breakpoint count";
        breakpoint_ram: 268_439_552 "spill binding exceeded breakpoint RAM";
        binding_reads: 237 "spill binding exceeded routing reads";
        topology.ram_bytes: 52_224 "annual topology resource limit";
        topology.operations: 1_124 "annual topology resource limit";
        sums.ram_bytes: 32_256 "annual aggregation resource limit: RAM";
        sums.ram_bytes: 56_320 "annual aggregation resource limit: bands or RAM";
        sums.bands: 47 "annual aggregation resource limit: bands or RAM";
        sums.operations: 712 "annual aggregation resource limit: operations";
        annual.ram_bytes: 124_416 "annual resource limit: admission";
        annual.nodes: 47 "annual resource limit: admission";
        annual.bands: 47 "annual resource limit: admission";
        annual.events: 714 "annual resource limit: events";
        transfers.leaves: 36 "annual transfer resource limit";
        transfers.ram_bytes: 10_216 "annual transfer resource limit";
        records.ram_bytes: 5_888 "annual record resource limit";
        records.source_reads: 2 "annual record resource limit";
        flow.absolute_litres: 18_082_062_618 "fine-flow resource limit";
        flow.operations: 12_688 "fine-flow resource limit";
        metrics.ram_bytes: 11_776 "flow metrics resource limit: lakes or RAM";
        metrics.ram_bytes: 12_224 "flow metrics resource limit: lake boundary edges or RAM";
        metrics.lakes: 7 "flow metrics resource limit: lakes or RAM";
        metrics.lake_edges: 7 "flow metrics resource limit: lake boundary edges or RAM";
        metrics.operations: 14_560 "flow metrics resource limit: operations";
        extraction: 5_346 "saved-flow extraction resource limit";
    };
    for (name, set, least, why) in table {
        let refused = |n: u64| {
            let mut caps = Caps::ample();
            set(&mut caps, n);
            let mut chain = Chain::new(&world, caps);
            let failed = STAGES.iter().find_map(|(_, run)| run(&mut chain).err());
            failed.map(|e| cause(&*e))
        };
        assert_eq!(refused(least - 1).as_deref(), Some(why), "{name}");
        assert_ne!(refused(least).as_deref(), Some(why), "{name}");
    }
    // Without a pit the tree uses exactly what it reserves beforehand.
    let mut c = World::draw("0", 0, 0).before("saddles");
    c.caps.mst.io_operations = 24;
    let changes = changes! { c: Chain =>
        "known minimum I/O reservation": c.caps.mst.io_operations = 23;
    };
    refuses(&c, Chain::accept, changes);
}
