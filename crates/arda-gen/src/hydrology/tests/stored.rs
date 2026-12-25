//! The private scratch files: what a damaged, truncated or foreign one is
//! refused for, and what a failed write leaves behind.
use super::codecs::exterior;
use super::*;
use crate::hydrology::external_sort::{SortBudget, SortWork};
use crate::hydrology::hierarchy::{ElderLink, Store};
use crate::hydrology::mst::accepted_sort::{AcceptedSorter, EdgeReader, SortError, SortLimits};
use crate::hydrology::mst::io::{self, Meter, StageError};
use crate::hydrology::mst::slots::{self, SlotStore};
use crate::hydrology::saddles::{edge_key, Node};
use crate::hydrology::scratch::{evict, FileError, Page, Scratch};
use std::fs;

/// Checks that `read` notices any change to the first `sealed` bytes of a file,
/// and a file one byte shorter or longer.
fn notices_damage(path: &Path, sealed: usize, mut read: impl FnMut() -> bool) {
    assert!(read(), "{path:?} is intact");
    let whole = fs::read(path).unwrap();
    for i in 0..sealed {
        let mut bytes = whole.clone();
        bytes[i] ^= 1;
        fs::write(path, &bytes).unwrap();
        assert!(!read(), "{path:?}: byte {i}");
    }
    let longer = [&whole[..], &[0]].concat();
    for bytes in [&whole[..whole.len() - 1], &longer] {
        fs::write(path, bytes).unwrap();
        assert!(!read(), "{path:?}: {} bytes", bytes.len());
    }
    fs::write(path, whole).unwrap();
}

#[test]
fn damaged_streams_of_the_tree_are_noticed() {
    let mut routing = World::draw(PITS, 0, 0).solve().routing;
    let caps = Caps::ample();
    // The header of the minima was checked before the stream was handed on.
    for byte in [64, 71, 72, 111] {
        let (dir, _temp) = room();
        let mut tree = mst::produce(&mut routing, &dir, caps.mst).unwrap();
        let path = dir.join("mst-minima.rows");
        let mut bytes = fs::read(&path).unwrap();
        bytes[byte] ^= 1;
        fs::write(&path, bytes).unwrap();
        let read = tree.minima.by_ref().last();
        assert!(read.is_some_and(|m| m.is_err()) && tree.minima.next().is_none());
    }
    let (dir, _temp) = room();
    let edges = mst::produce(&mut routing, &dir, caps.mst).unwrap().edges;
    let replay = || refusal(edges.replay(caps.replay).map(all));
    let path = dir.join("accepted-run-1-0.bin");
    let read = || edges.replay(caps.replay).is_ok_and(|e| all(e).is_ok());
    notices_damage(&path, 32 + 3 * 32, read);
    assert_eq!(replay(), "");
    let mut bytes = fs::read(&path).unwrap();
    bytes[32..].rotate_left(32);
    fs::write(&path, bytes).unwrap();
    // A stream ends at its first failure and cannot be replayed past it.
    let mut failed = edges.replay(caps.replay).unwrap();
    let read: Vec<_> = failed.by_ref().map(refusal).collect();
    let wrong = "corrupt accepted-edge stream: run order";
    assert_eq!(read, ["", "", wrong]);
    let again = failed.replay(caps.replay);
    assert!(matches!(again, Err(SortError::Poisoned)));
}

/// Slots over `n` minima in the first cells of a 200 by 2 domain, with one
/// cached page and at most so many comparisons.
fn slots_over(dir: &Path, n: u32, comparisons: u64) -> Result<SlotStore, StageError> {
    let extent = Extent::new(200, 2).unwrap();
    let mut meter = Meter::new(u128::MAX, u64::MAX);
    let mut minima = Scratch::create(dir.join("minima"), &mut meter)?;
    minima.append(&io::header(extent, 0, u64::from(n), 16)?, &mut meter)?;
    for (at, floor_mm) in extent.indices().zip(-50..).take(n as usize) {
        minima.append(&io::minimum_bytes(Minimum { at, floor_mm }), &mut meter)?;
    }
    let caps = ample! { slots::Limits: reads writes; cache_pages 1, comparisons comparisons };
    let meter = Meter::new(u128::MAX, u64::MAX);
    SlotStore::create(dir, extent, n, &mut minima, meter, caps)
}

#[test]
fn slots_bind_join_and_keep_their_minima() {
    let (dir, _temp) = room();
    let mut s = slots_over(&dir, 130, AMPLE).unwrap();
    for i in [0, 1, 63, 64, 129] {
        assert_eq!(s.bind(cell(i)).unwrap(), i);
    }
    // Nothing is read or compared past the last minimum.
    let spent = |s: &SlotStore| [s.work().reads, s.work().comparisons];
    let before = spent(&s);
    assert!(refusal(s.bind(cell(130))).ends_with("unknown closed owner"));
    assert_eq!(spent(&s), before.map(|n| n + 7));
    // Equal ranks join under the lower slot, whichever comes first.
    assert!(s.join(1, 0).unwrap() && s.join(64, 65).unwrap() && s.join(65, 1).unwrap());
    assert!(!s.join(0, 64).unwrap());
    let shapes = [0, 1, 64, 65].map(|i| s.read(i).unwrap());
    let shapes = shapes.map(|r| (r.parent, r.rank));
    assert_eq!(shapes, [(0, 2), (0, 0), (0, 1), (64, 0)]);
    assert_eq!((s.root(65).unwrap(), s.count()), (0, 131));
    let outer = s.read(130).unwrap();
    assert_eq!((outer.minimum, outer.floor_mm), (None, i32::MIN));
    let row = s.read(2).unwrap();
    let changes = changes! { r: (u32, slots::Slot) =>
        "slot identity/range": r.1.parent = 131, r.1.frozen = 131, r.1.rank = 32, r.1.minimum = None;
        "changed immutable minimum": r.1.floor_mm += 1;
        "slot index": r.0 = 131;
        "": r.1.parent = 130, r.1.rank = 31, r.1.parent = 3;
    };
    refuses(&(2, row), |r| s.write(r.0, r.1), changes);
    let mut other = s.read(3).unwrap();
    other.parent = 2;
    // One page is resident: it is written as soon as another is read.
    let pages = || fs::read(dir.join("mst-slots.pages")).unwrap();
    assert!(s.read(64).is_ok() && s.read(130).is_ok());
    let before = pages();
    s.write(3, other).unwrap();
    assert!(pages() == before && s.read(64).is_ok() && pages() != before);
    assert!(matches!(s.root(2), Err(StageError::Cycle)));
    assert!(refusal(s.read(131)).ends_with("slot index"));
    // Two comparisons order three minima, so three leave one.
    assert!(slots_over(&room().0, 3, 1).is_err());
    let (dir, _temp) = room();
    let mut s = slots_over(&dir, 3, 3).unwrap();
    assert!(s.compare().is_ok() && s.compare().is_err());
    let read = || s.read(0).is_ok() && s.flush().is_ok();
    notices_damage(&dir.join("mst-slots.pages"), 64 + 4_096, read);
}

/// A page that cannot be written back stays resident with its changes.
#[test]
fn a_failed_write_keeps_the_page() {
    let page = |dirty| Page {
        bytes: Box::new([7; 4_096]),
        dirty,
    };
    let mut cache = [(1, page(true)), (2, page(false))].into();
    let mut fifo = [1, 2].into();
    let full = |_, _: &[u8]| Err(FileError::Limit("I/O bytes"));
    assert!(evict(&mut cache, &mut fifo, full).is_err());
    assert_eq!((cache.len(), &fifo), (2, &[1, 2].into()));
    let mut written = Vec::new();
    let keep = |k, b: &[u8]| {
        written.push((k, b.len()));
        Ok(())
    };
    assert!(evict(&mut cache, &mut fifo, keep).is_ok());
    assert_eq!(written, [(1, 4_096)]);
    // A clean page is dropped unwritten, and an empty cache has nothing to drop.
    assert!(evict(&mut cache, &mut fifo, full).is_ok() && cache.is_empty());
    assert!(evict(&mut cache, &mut fifo, full).is_ok());
}

#[test]
fn scratch_calls_are_charged_before_they_run() {
    let (dir, _temp) = room();
    let path = dir.join("a");
    let m = &mut Meter::new(9, 9);
    let mut file = Scratch::create(path.clone(), m).unwrap();
    file.write(2, b"abc", m).unwrap();
    let mut read = [0; 5];
    file.read(0, &mut read, m).unwrap();
    assert_eq!((&read, file.length(m).unwrap()), (b"\0\0abc", 5));
    assert_eq!((m.work.bytes, m.work.operations), (8, 6));
    let why = |e| match e {
        FileError::Limit(what) => what.to_owned(),
        FileError::Io { path, source } => format!("{:?} {:?}", path.file_name(), source.kind()),
    };
    assert_eq!(file.append(b"xy", m).map_err(why).unwrap_err(), "I/O bytes");
    assert_eq!(m.work.operations, 6);
    // The seek and the short read stay charged, so the calls run out below.
    let short = file.read(5, &mut [0], m).map_err(why).unwrap_err();
    assert_eq!(short, r#"Some("a") UnexpectedEof"#);
    assert_eq!(m.work.operations, 8);
    let again = Scratch::create(path.clone(), m).map(drop).map_err(why);
    assert_eq!(again.unwrap_err(), r#"Some("a") AlreadyExists"#);
    let spent = Scratch::open(path, m).map(drop).map_err(why);
    assert_eq!(spent.unwrap_err(), "I/O operations");
}

fn wide() -> Extent {
    Extent::new(1_024, 3).unwrap()
}
/// The `i`-th of up to a thousand different edges with many equal sills.
fn edge(i: u32) -> Saddle {
    let from = (i * 17) % 1_000;
    Saddle {
        left: Node::Closed(cell(i % 101 + 1)),
        right: Node::Exterior,
        sill_mm: (i % 7) as i32 - 3,
        from: cell(from),
        to: Some(cell(from + 1)),
    }
}
/// Sorts the numbered edges of `n` expected ones, `batch` at a time.
fn sorted(dir: &Path, edges: &[u32], n: u64, batch: u64) -> Result<EdgeReader, SortError> {
    let caps = SortLimits::required(dir, n, batch)?;
    let mut sort = AcceptedSorter::create(dir, wide(), n, caps)?;
    for &i in edges {
        sort.push(edge(i))?;
    }
    sort.finish()
}

/// However many runs are written and merged, the same file comes out.
#[test]
fn accepted_edges_sort_the_same_in_any_batches() {
    for n in [0, 1, 2, 3, 8, 9, 34, 257] {
        let shuffled: Vec<_> = (0..n).map(|i| i * 73 % n).collect();
        let mut files = Vec::new();
        for batch in [1, 2, 3, 8, 64, 512] {
            let (dir, _temp) = room();
            let reader = sorted(&dir, &shuffled, u64::from(n), batch).unwrap();
            files.push(fs::read(reader.path()).unwrap());
            let keys = reader.map(|e| edge_key(wide(), e.unwrap()));
            let keys: Vec<_> = keys.collect();
            assert!(keys.len() == n as usize && keys.is_sorted());
        }
        assert!(files.windows(2).all(|f| f[0] == f[1]), "{n} edges");
    }
}

/// What a sort reserves: batch, memory, disk, file bytes, file calls and
/// comparisons. A sort with less does not begin.
#[test]
fn sort_reservations_are_exact() {
    let (dir, _temp) = room();
    for (n, batch, reserved) in [
        (0, 1, [1, 66_080, 64, 64, 10, 0]),
        (1, 4, [1, 66_080, 128, 128, 11, 2]),
        (9, 4, [4, 66_272, 768, 1_408, 38, 117]),
        (257, 1, [1, 66_080, 32_896, 84_736, 2_670, 7_453]),
        (257, 100, [100, 72_416, 16_640, 33_152, 42, 4_626]),
        (5_000, 16, [16, 67_040, 340_032, 1_302_976, 3_424, 165_000]),
    ] {
        let l = SortLimits::required(&dir, n, batch).unwrap();
        let room = [l.buffer_records, l.ram_bytes, l.scratch_bytes];
        let work = [l.io_bytes as u64, l.io_operations, l.comparisons];
        assert_eq!([room, work].concat(), reserved, "{n} by {batch}");
    }
    let changes = changes! { l: SortLimits =>
        "RAM": l.ram_bytes -= 1;
        "scratch": l.scratch_bytes -= 1;
        "I/O bytes": l.io_bytes -= 1;
        "I/O operations": l.io_operations -= 1;
        "comparisons": l.comparisons -= 1;
        "zero run buffer": l.buffer_records = 0;
    };
    let caps = SortLimits::required(&dir, 9, 4).unwrap();
    let create = |l: &mut SortLimits| AcceptedSorter::create(&room().0, wide(), 9, *l);
    refuses(&caps, create, changes);
    let huge = SortLimits::required(&dir, u64::MAX, 1);
    assert!(matches!(huge, Err(SortError::Overflow)));
    let l = ReadLimits::required(&dir, 257).unwrap();
    let bytes = (l.ram_bytes, l.io_bytes);
    assert_eq!(bytes, (8_192 + 160, 32 + 257 * 32));
    assert_eq!((l.io_operations, l.comparisons), (3 + 3, 256));
    struct Budget(SortWork, SortWork);
    impl SortBudget for Budget {
        type Error = SortError;
        fn account(&mut self) -> (SortWork, &mut SortWork) {
            (self.0, &mut self.1)
        }
    }
    let mut b = Budget(SortWork::default(), SortWork::default());
    (b.0.io_bytes, b.0.io_operations, b.0.comparisons) = (9, 2, 1);
    let calls = [10, 9, 1, 0, 0].map(|bytes| b.io(bytes).is_ok());
    assert_eq!(calls, [false, true, false, true, false]);
    assert!(b.compare(&1, &2).is_ok() && b.compare(&1, &2).is_err());
}

#[test]
fn the_sort_refuses_repeats_strays_and_taken_files() {
    for batch in [1, 2, 66] {
        let edges: Vec<_> = (0..65).chain([0]).collect();
        let repeat = refusal(sorted(&room().0, &edges, 66, batch));
        assert_eq!(repeat, "duplicate accepted edge", "{batch}");
    }
    let (dir, _temp) = room();
    assert!(refusal(sorted(&dir, &[0], 2, 1)).ends_with("expected edge count"));
    // The directory is claimed, and then a run of the first sort is in the way.
    assert!(matches!(sorted(&dir, &[0], 1, 1), Err(SortError::Io(_))));
    fs::remove_file(dir.join("accepted-sort.lock")).unwrap();
    assert!(matches!(sorted(&dir, &[1], 1, 1), Err(SortError::Io(_))));
    assert!(refusal(sorted(&room().0, &[0, 1, 2], 2, 1)).ends_with("edges"));
    let (dir, _temp) = room();
    let caps = SortLimits::required(&dir, 1, 1).unwrap();
    let mut sort = AcceptedSorter::create(&dir, wide(), 1, caps).unwrap();
    let mut stray = edge(0);
    stray.right = stray.left;
    assert!(refusal(sort.push(stray)).ends_with("saddle"));
    assert!(matches!(sort.push(edge(0)), Err(SortError::Poisoned)));
    assert!(matches!(sort.finish(), Err(SortError::Poisoned)));
}

/// The basins, elders and link count a build of the pits hands to its store.
type Output = (Vec<BasinNodeRow>, Vec<ElderLink>, u64);

#[test]
fn basin_rows_are_written_once_in_order() {
    let c = World::draw(PITS, 0, 0).solve();
    let write = |out: &Output, dir: &Path| -> Outcome<DiskHierarchyStore> {
        let mut store = basin_store(dir, c.world.extent, Caps::ample().disk)?;
        store.reserve(4, 5)?;
        for row in &c.basins {
            row.parent.map_or(Ok(()), |up| store.link(up, row.id))?;
        }
        assert!(store.emit(c.basins[0].clone()).is_err(), "links come first");
        store.finish_links(out.2)?;
        out.0.iter().try_for_each(|row| store.emit(row.clone()))?;
        out.1.iter().try_for_each(|&row| store.emit_elder(row))?;
        store.finish()?;
        Ok(store)
    };
    let elder = |b: &BasinNodeRow| ElderLink {
        leaf: b.id,
        elder_parent: None,
        spill: b.spill.unwrap(),
    };
    let elders = c.basins[..3].iter().map(elder).collect();
    let valid = (c.basins.clone(), elders, 4);
    let changes = changes! { o: Output =>
        "expected link count": o.2 = 3;
        "basin output count/order": o.0.swap(0, 1), o.0.push(o.0[4].clone()), o.0[1] = o.0[0].clone();
        "too many child references": o.0[4].children.count = 3;
        "elder output count/order": o.1.swap(0, 1), o.1[1] = o.1[0], o.1.push(o.1[2]);
        "incomplete elder output": o.1.truncate(2), o.0.truncate(2), o.0.truncate(4);
    };
    refuses(&valid, |out| write(out, &room().0), changes);
    let (dir, _temp) = room();
    let mut store = write(&valid, &dir).unwrap();
    assert!(refusal(store.union(0)).ends_with("already finished"));
    assert!(store.output_node(5).is_err());
    let basins = store.output_paths().unwrap().0.to_path_buf();
    let head = [&b"ARDAHSP1"[..], &[2, 0, 0, 0, 0, 0, 0, 0]].concat();
    assert_eq!(fs::read(&basins).unwrap()[..16], head);
    notices_damage(&basins, 64, || store.output_node(4).is_ok());
}

#[test]
fn basin_pages_are_reserved_checked_and_kept() {
    let (extent, caps) = (Extent::new(8, 5).unwrap(), Caps::ample().disk);
    let (dir, _temp) = room();
    let mut store = basin_store(&dir, extent, caps).unwrap();
    assert!(refusal(store.union(0)).ends_with("not reserved"));
    assert!(store.output_counts().is_err());
    for (unions, nodes) in [(0, 0), (42, 81), (4, 4), (4, 6)] {
        let refused = refusal(store.reserve(unions, nodes));
        assert!(refused.ends_with("table counts"), "{unions} {nodes}");
    }
    store.reserve(4, 5).unwrap();
    assert!(refusal(store.reserve(4, 5)).ends_with("repeated reserve"));
    // Neither written nor inside the table.
    assert!(refusal(store.node(0)).ends_with("checksum"));
    assert!(refusal(store.node(5)).ends_with("record index"));
    store.put_union(3, exterior(3)).unwrap();
    store.flush().unwrap();
    let read = || store.union(3).is_ok() && store.flush().is_ok();
    notices_damage(&dir.join("hierarchy-unions.pages"), 64 + 4_096, read);
}
