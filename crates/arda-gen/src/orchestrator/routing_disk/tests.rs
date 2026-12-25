use super::*;
use crate::orchestrator::tests::fixtures::{flipped, refusal};
use crate::temp::Temp;
use std::fs;

/// 900 cells: three full pages and 132 records of a fourth.
fn extent() -> Extent {
    Extent::new(300, 3).unwrap()
}

fn at(raw: u32) -> CellIndex {
    CellIndex::new(raw, extent()).unwrap()
}

/// A dry cell at height zero that is its own terminal.
fn owned(at: CellIndex, extent: Extent) -> CellRecord {
    let mut bytes = CellRecord::prepared(0, false).encode();
    bytes[8..12].copy_from_slice(&at.raw().to_le_bytes());
    CellRecord::decode(bytes, extent, at).unwrap()
}

type Cells = Vec<Result<CellRecord, u8>>;

fn cells(count: usize) -> Cells {
    vec![Ok(CellRecord::prepared(0, false)); count]
}

fn create(directory: &Path, cells: Cells) -> Result<DiskRoutingStore, CreateError<u8>> {
    let limits = DiskLimits {
        cache_bytes: 3 * CACHE_CHARGE,
        scratch_bytes: DiskRoutingStore::scratch_required(extent()),
        io_bytes: 1 << 30,
        io_operations: 1 << 20,
    };
    DiskRoutingStore::try_create(directory, extent(), cells, limits)
}

#[test]
fn records_survive_page_eviction() {
    let dir = Temp::new();
    let mut store = create(&dir, cells(900)).unwrap();
    for cell in (0..900).map(|i| at(i * 271 % 900)) {
        store.write(cell, owned(cell, extent())).unwrap();
        assert!(store.cache.len() <= 2);
    }
    assert_eq!(store.cache.len(), 2);
    store.flush().unwrap();
    assert!(store.cache.is_empty());
    // Pages that were only read are not written back.
    store.records.file = fs::File::open(dir.join("routing.pages")).unwrap();
    for cell in extent().indices() {
        assert_eq!(store.read(cell).unwrap(), owned(cell, extent()));
    }
}

/// One bad record spoils its whole page, and unused records must stay blank.
#[test]
fn a_damaged_page_is_refused() {
    let dir = Temp::new();
    let mut store = create(&dir, cells(900)).unwrap();
    let intact = fs::read(dir.join("routing.pages")).unwrap();
    let reserved = flipped(&intact, std::iter::once(32 + 17 * 16 + 14)).map(|bytes| (bytes, 0));
    let unused = flipped(&intact, 32 + 900 * 16..32 + 1_024 * 16);
    for (damaged, cell) in reserved.chain(unused.map(|bytes| (bytes, 899))) {
        fs::write(dir.join("routing.pages"), damaged).unwrap();
        assert!(refusal(store.read(at(cell))).starts_with("invalid"));
    }
}

#[test]
fn terrain_cannot_change() {
    let dir = Temp::new();
    let mut store = create(&dir, cells(900)).unwrap();
    let larger = Extent::new(301, 3).unwrap();
    let foreign = CellIndex::new(900, larger).unwrap();
    for (record, reason) in [
        (CellRecord::prepared(1, false), "immutable terrain"),
        (CellRecord::prepared(0, true), "immutable terrain"),
        (owned(foreign, larger), "replacement record"),
    ] {
        assert!(refusal(store.write(at(0), record)).ends_with(reason));
    }
    assert!(store.read(foreign).is_err());
    assert!(store.push(Tape::Component, foreign).is_err());
    // The sea floods fresh, low cells, each once.
    store.mark_marine(at(0)).unwrap();
    assert_eq!(store.read(at(0)).unwrap(), CellRecord::prepared(0, true));
    store.write(at(1), owned(at(1), extent())).unwrap();
    assert!(store.mark_marine(at(0)).is_err() && store.mark_marine(at(1)).is_err());
    let hills = vec![Ok(CellRecord::prepared(1, false)); 900];
    let mut hills = create(&Temp::new(), hills).unwrap();
    assert!(hills.mark_marine(at(0)).is_err());
}

#[test]
fn a_tape_exposes_only_what_was_pushed() {
    let dir = Temp::new();
    let mut store = create(&dir, cells(900)).unwrap();
    let [tape, other] = [Tape::Component, Tape::Frontier];
    for cell in extent().indices() {
        store.push(tape, cell).unwrap();
    }
    assert!(refusal(store.push(tape, at(0))).contains("exceeded"));
    for raw in (0..900).rev() {
        assert_eq!(store.get(tape, raw).unwrap(), at(raw));
    }
    assert_eq!((store.len(tape), store.len(other)), (900, 0));
    store.clear(tape).unwrap();
    assert!(store.get(tape, 0).is_err());
    store.push(tape, at(3)).unwrap();
    assert_eq!(store.get(tape, 0).unwrap(), at(3));
    assert!(store.get(tape, 1).is_err());
    fs::write(dir.join("component.tape"), 900_u32.to_le_bytes()).unwrap();
    assert!(refusal(store.get(tape, 0)).ends_with("stored tape ordinal"));
}

#[test]
fn a_store_needs_a_complete_fresh_source() {
    let (mut failing, mut routed) = (cells(901), cells(900));
    failing[900] = Err(7);
    routed[7] = Ok(owned(at(7), extent()));
    for (cells, reason) in [
        (failing, "routing prepared source failed"),
        (cells(899), "too few prepared records"),
        (cells(901), "too many prepared records"),
        (routed, "prepared record is not fresh"),
    ] {
        let refused = refusal(create(&Temp::new(), cells));
        assert!(refused.ends_with(reason), "{refused}");
    }
}
