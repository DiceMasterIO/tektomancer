use super::*;
use crate::orchestrator::tests::fixtures::{flipped, refusal};
use crate::temp::Temp;
use std::fs;

/// 361 cells: seven full pages and four records of an eighth.
fn extent() -> Extent {
    Extent::new(19, 19).unwrap()
}

fn at(raw: u32) -> CellIndex {
    CellIndex::new(raw, extent()).unwrap()
}

/// A cell of a larger world.
fn foreign() -> CellIndex {
    CellIndex::new(500, Extent::new(1, 501).unwrap()).unwrap()
}

/// A record as the annual solve supplies it, before routing.
fn fresh(n: u32) -> FlowRecord {
    FlowRecord {
        net: i128::from(n) - 180,
        lake: Some(BasinId(n.into())),
        surface_mm: -17,
        ..FlowRecord::default()
    }
}

/// Every field at an extreme.
fn full(net: i128) -> FlowRecord {
    FlowRecord {
        net,
        parent: Some(at(360)),
        visited: true,
        selected: u8::MAX,
        exterior: true,
        lake: Some(BasinId(u64::MAX)),
        surface_mm: i32::MIN,
        metrics: FlowMetrics {
            catchment_cells: u32::MAX,
            drainage_cells: u32::MAX - 1,
            pending: 8,
            max_in_order: u8::MAX,
            max_in_ties: 8,
            order: u8::MAX - 1,
            hand_distance_mm: u64::MAX - 1,
            hand_at: Some(at(359)),
            scalar_annual: u64::MAX,
        },
    }
}

type Rows = Vec<std::result::Result<FlowRecord, u8>>;

fn rows(count: u32) -> Rows {
    (0..count).map(|n| Ok(fresh(n))).collect()
}

fn create(path: &Path, rows: Rows) -> std::result::Result<DiskFlowStore, CreateError<u8>> {
    let limits = FlowLimits {
        cache_pages: 2,
        ram_bytes: ram_required(path, 2).unwrap(),
        scratch_bytes: scratch_required(extent()),
        io_bytes: 1 << 30,
        io_operations: 1 << 20,
    };
    DiskFlowStore::create(path, extent(), rows, limits)
}

#[test]
fn records_survive_page_eviction() {
    let dir = Temp::new();
    let mut store = create(&dir.join("flow"), rows(361)).unwrap();
    let mut expected: Vec<_> = (0..361).map(fresh).collect();
    for n in [0, 50, 51, 101, 102, 305, 306, 360] {
        let record = &mut expected[n as usize];
        assert_eq!(store.read(at(n)).unwrap(), *record);
        *record = full(i128::from(n));
        store.write(at(n), *record).unwrap();
        assert!(store.cache.len() <= 2);
    }
    assert!(store.read(foreign()).is_err());
    assert!(store.write(foreign(), fresh(0)).is_err());
    store.flush().unwrap();
    assert!(store.cache.is_empty());
    // Pages that were only read are not written back.
    store.file = File::open(dir.join("flow")).unwrap();
    let stored = (0..361).map(|n| store.read(at(n)).unwrap());
    assert_eq!(stored.collect::<Vec<_>>(), expected);
}

/// Any other bytes are refused, even with a matching checksum, or are the one
/// encoding of another record.
#[test]
fn a_record_has_one_encoding() {
    let decode = |bytes: &[u8]| decode_record(bytes, extent());
    for record in [FlowRecord::default(), fresh(2), full(i128::MIN), full(1)] {
        let bytes = encode_record(record, extent()).unwrap();
        assert_eq!(decode(&bytes).unwrap(), record);
        assert!(decode(&bytes[..79]).is_err());
        for bit in 0..640 {
            let mut other = bytes;
            other[bit / 8] ^= 1 << (bit % 8);
            assert!(decode(&other).is_err(), "bit {bit}");
            let sum = checksum(&other[..72]);
            other[72..].copy_from_slice(&sum.to_le_bytes());
            if let Ok(read) = decode(&other) {
                assert_eq!(encode_record(read, extent()).unwrap(), other);
            }
        }
    }
    let impossible: [fn(&mut FlowRecord); 7] = [
        |r| r.parent = Some(at(0)),
        |r| (r.parent, r.visited) = (Some(foreign()), true),
        |r| r.surface_mm = 1,
        |r| r.metrics.hand_at = Some(foreign()),
        |r| r.metrics.hand_distance_mm = 0,
        |r| r.metrics.pending = 9,
        |r| r.metrics.max_in_ties = 9,
    ];
    for change in impossible {
        let mut record = FlowRecord::default();
        change(&mut record);
        assert!(encode_record(record, extent()).is_err(), "{record:?}");
    }
}

/// Every byte of the first page, and of the last with its unused rows.
#[test]
fn a_damaged_page_is_refused() {
    let dir = Temp::new();
    let path = dir.join("flow");
    let mut store = create(&path, rows(361)).unwrap();
    let intact = fs::read(&path).unwrap();
    for (page, cell) in [(0, 0), (7, 360)] {
        let bytes = HEADER + page * PAGE..HEADER + (page + 1) * PAGE;
        for damaged in flipped(&intact, bytes) {
            fs::write(&path, damaged).unwrap();
            assert!(refusal(store.read(at(cell))).starts_with("invalid"));
        }
    }
    fs::write(&path, &intact[1..]).unwrap();
    assert!(refusal(store.read(at(360))).starts_with("fine-flow I/O"));
    assert!(store.cache.is_empty());
}

#[test]
fn a_store_needs_a_complete_fresh_source() {
    let create = |rows| refusal(create(&Temp::new().join("flow"), rows));
    let mut failing = rows(362);
    failing[361] = Err(7);
    assert!(create(failing).ends_with("source failed"));
    assert!(create(rows(360)).ends_with("short source"));
    assert!(create(rows(362)).ends_with("long source"));
    let routed: [fn(&mut FlowRecord); 7] = [
        |r| r.visited = true,
        |r| r.parent = Some(at(0)),
        |r| r.selected = 1,
        |r| r.exterior = true,
        |r| r.metrics.pending = 1,
        |r| r.metrics.catchment_cells = 1,
        |r| r.metrics.hand_at = Some(at(0)),
    ];
    for change in routed {
        let mut rows = rows(361);
        change(rows[60].as_mut().unwrap());
        assert!(create(rows).ends_with("already routed"));
    }
}

/// Closing the store does not try the failed write again.
#[test]
fn a_failed_write_keeps_the_dirty_page() {
    let dir = Temp::new();
    let path = dir.join("flow");
    let mut store = create(&path, rows(361)).unwrap();
    let before = fs::read(&path).unwrap();
    store.write(at(0), full(9)).unwrap();
    store.file = File::open(&path).unwrap();
    for _ in 0..2 {
        assert!(refusal(store.flush()).starts_with("fine-flow I/O"));
    }
    // A resident page needs no further I/O.
    store.meter.limits.io_operations = 0;
    assert_eq!(store.read(at(0)).unwrap(), full(9));
    assert!(refusal(store.read(at(51))).ends_with("exceeded I/O"));
    drop(store);
    assert_eq!(fs::read(&path).unwrap(), before);
}
