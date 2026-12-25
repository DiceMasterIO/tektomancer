use super::*;
use crate::hydrology::routing::CellRecord;
use crate::orchestrator::child_links::DiskChildLinks;
use crate::orchestrator::flow_disk::{DiskFlowStore, FlowLimits};
use crate::orchestrator::routing_disk::{DiskLimits, DiskRoutingStore};
use crate::orchestrator::tests::fixtures::{world, Bad};
use crate::temp::Temp;
use std::fs;

fn admitted(config: GenerateConfig, limits: HydrologyLimits) -> Result<GenerationReservations> {
    let scratch = Path::new("/worlds/one/.tektomancer-hydrology-scratch");
    Ok(admit(config, scratch, limits)?.reservations)
}

/// RAM, scratch, I/O bytes, I/O calls and logical work of whole worlds: every
/// stage's formula ends in one of these sums. The last number of the default
/// world is the one in logic/02.
#[test]
fn whole_worlds_have_known_needs() {
    let [ample, mut roomy, mut dry] = [HydrologyLimits::default(); 3];
    (roomy.ram_bytes, dry.max_closed_leaves) = (128 << 30, 0);
    let (default, largest) = (GenerateConfig::default(), world(4_000, 4_000));
    let micro = (GenerateConfig::MICRO, ample);
    let needs = [
        "8106042577 310356228 292769669082412 134923518290 191805505556",
        "15490060753 5786320900 5866727682653068 2673051069709 4685132212727",
        "120479903297 182972835564 188969190558782364 86139938521875 159983978103987",
    ];
    for ((config, limits), needed) in [micro, (default, ample), (largest, roomy)]
        .into_iter()
        .zip(needs)
    {
        let r = admitted(config, limits).unwrap();
        let (ram, scratch, bytes) = (r.ram_bytes, r.scratch_bytes, r.io_bytes);
        let (calls, work) = (r.io_operations, r.logical_operations);
        assert_eq!(format!("{ram} {scratch} {bytes} {calls} {work}"), needed);
    }
    // No capacity shrinks to fit a world into the default limits.
    assert!(admitted(largest, ample).is_err());
    assert!(admitted(GenerateConfig::MICRO, dry).is_ok());
}

#[test]
fn every_resource_is_capped() {
    let r = admitted(GenerateConfig::MICRO, HydrologyLimits::default()).unwrap();
    let exact = HydrologyLimits {
        ram_bytes: r.ram_bytes,
        spatial_scratch_bytes: r.spatial_scratch_bytes,
        combined_scratch_bytes: r.scratch_bytes,
        global_event_operations: r.logical_operations,
        global_io_bytes: r.io_bytes,
        global_io_operations: r.io_operations,
        ..HydrologyLimits::default()
    };
    admitted(GenerateConfig::MICRO, exact).unwrap();
    let short: [Bad<HydrologyLimits>; 6] = [
        (|l| l.ram_bytes -= 1, "RAM bytes"),
        (|l| l.spatial_scratch_bytes -= 1, "spatial scratch bytes"),
        (|l| l.combined_scratch_bytes -= 1, "combined scratch bytes"),
        (|l| l.global_event_operations -= 1, "logical operations"),
        (|l| l.global_io_bytes -= 1, "I/O bytes"),
        (|l| l.global_io_operations -= 1, "I/O operations"),
    ];
    for (shorten, name) in short {
        let mut limits = exact;
        shorten(&mut limits);
        let refused = admitted(GenerateConfig::MICRO, limits).unwrap_err();
        let missing = matches!(refused, AdmissionError::Limit { resource, required, limit }
            if (resource, required) == (name, limit + 1));
        assert!(missing, "{refused}");
    }
}

/// 300 cells fill two pages behind a 32-byte header, and two tapes of
/// ordinals. Limit number `short` is one too low.
fn routing(dir: &Path, short: usize) -> bool {
    let less = |limit| u64::from(short == limit);
    let limits = DiskLimits {
        cache_bytes: 2 * 8_192 - less(0),
        scratch_bytes: 32 + 2 * 4_096 + 2 * 4 * 300 - less(1),
        io_bytes: u128::from(32 + 2 * 4_096 - less(2)),
        io_operations: 2 * 3 - less(3),
    };
    let cells = [CellRecord::prepared(0, false); 300].map(Ok::<_, u8>);
    DiskRoutingStore::try_create(dir, Extent::new(300, 1).unwrap(), cells, limits).is_ok()
}

/// 361 records of 80 bytes fill eight pages behind a 64-byte header.
fn flow(dir: &Path, short: usize) -> bool {
    let less = |limit| u64::from(short == limit);
    let path = dir.join("flow");
    let limits = FlowLimits {
        cache_pages: 1 - u32::from(short == 0),
        ram_bytes: 8_192 + 16_384 + 4 * path.as_os_str().len() as u64 - less(1),
        scratch_bytes: 64 + 8 * 4_096 - less(2),
        io_bytes: u128::from(64 + 8 * 4_096 - less(3)),
        io_operations: 2 + 8 - less(4),
    };
    let rows = (0..361).map(|_| Ok::<_, u8>(fine_flow::FlowRecord::default()));
    DiskFlowStore::create(&path, Extent::new(19, 19).unwrap(), rows, limits).is_ok()
}

fn links(dir: &Path, short: usize) -> bool {
    let less = |limit| u64::from(short == limit);
    let mut limits = ChildLimits::required(dir, 2, 4).unwrap();
    limits.ram_bytes -= less(0);
    limits.scratch_bytes -= less(1);
    limits.io_bytes -= u128::from(less(2));
    limits.io_operations -= less(3);
    limits.comparisons -= less(4);
    DiskChildLinks::create(dir, limits).is_ok()
}

/// Every private store checks its whole reservation before it creates a file,
/// needs no more than that, and leaves the files of another one alone.
#[test]
fn stores_are_admitted_before_their_files_exist() {
    type Create = fn(&Path, usize) -> bool;
    let stores: [(usize, Create); 3] = [(4, routing), (5, flow), (5, links)];
    for (limits, create) in stores {
        let dir = Temp::new();
        let files = || fs::read_dir(&*dir).unwrap().map(|f| f.unwrap().path());
        for short in 0..limits {
            assert!(!create(&dir, short) && files().next().is_none(), "{short}");
        }
        assert!(create(&dir, limits));
        files().for_each(|file| fs::write(file, "kept").unwrap());
        assert!(!create(&dir, limits));
        assert!(files().all(|file| fs::read(file).unwrap() == b"kept"));
    }
}
