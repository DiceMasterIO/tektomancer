use super::*;
use crate::orchestrator::tests::fixtures::{flipped, refusal};
use crate::temp::Temp;

/// A store with exactly the construction reservation of `max` links.
fn empty(directory: &Path, buffer: u64, max: u64) -> DiskChildLinks {
    let limits = ChildLimits::required(directory, buffer, max).unwrap();
    DiskChildLinks::create(directory, limits).unwrap()
}

fn push(links: &mut DiskChildLinks, pairs: &[(u64, u64)]) -> Result<()> {
    let mut pairs = pairs.iter();
    pairs.try_for_each(|&(parent, child)| links.push(BasinId(parent), BasinId(child)))
}

fn finished(directory: &Path, buffer: u64, pairs: &[(u64, u64)]) -> DiskChildLinks {
    let count = pairs.len() as u64;
    let mut links = empty(directory, buffer, count);
    push(&mut links, pairs).unwrap();
    links.finish(count).unwrap();
    links.budget.limit = links.budget.limit.with_lookups(804).unwrap();
    links
}

fn words(words: &[u64]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

/// Any batch size works within its reservation, although no lookup here finds
/// its page cached.
#[test]
fn children_are_sorted_and_indexed() {
    for (count, buffer) in [(0, 1), (1, 1), (65, 1), (1_100, 17), (1_100, 4_096)] {
        let dir = Temp::new();
        let children = (0..count).map(|i| i * 73 % count);
        let mut pairs: Vec<_> = children.map(|c| (10_000 + 2 * (c % 400), c)).collect();
        let mut links = finished(&dir, buffer, &pairs);
        pairs.sort_unstable();
        let children: Vec<_> = pairs.iter().map(|pair| pair.1).collect();
        assert_eq!(fs::read(dir.join(CHILD_FILE)).unwrap(), words(&children));
        for parent in 10_000..10_804 {
            let before = pairs.partition_point(|pair| pair.0 < parent) as u64;
            let count = pairs.partition_point(|pair| pair.0 <= parent) as u64 - before;
            let offset = if count > 0 { before } else { 0 };
            links.cache_page = None;
            let span = links.span(BasinId(parent)).unwrap();
            assert_eq!(span, TableSpan { offset, count });
        }
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 3);
    }
}

#[test]
fn a_refused_link_ends_the_store() {
    let dir = Path::new("/scratch");
    assert!(ChildLimits::required(dir, 0, 1).is_err());
    assert!(ChildLimits::required(dir, u64::MAX, u64::MAX).is_err());
    let small = ChildLimits::required(dir, 1, 9).unwrap();
    assert!(small.with_lookups(u64::MAX).is_err());
    for (pairs, count, reason) in [
        (&[(3, 3)][..], 1, "self child"),
        (&[(9, 1), (9, 2), (9, 3)], 3, "limit: links"),
        (&[(9, 1), (9, 1)], 2, "duplicate child-link pair"),
        (&[(9, 1)], 2, "expected link count"),
    ] {
        for buffer in [1, 2] {
            let dir = Temp::new();
            let mut links = empty(&dir, buffer, 2);
            let pushed = push(&mut links, pairs);
            let refused = refusal(pushed.and_then(|()| links.finish(count)));
            assert!(refused.ends_with(reason), "{refused}");
            assert!(!dir.join(CHILD_FILE).exists());
            assert!(refusal(push(&mut links, &[(1, 2)])).ends_with("poisoned"));
            assert!(refusal(links.finish(count)).ends_with("poisoned"));
        }
    }
    let early = empty(&Temp::new(), 1, 1).span(BasinId(9));
    assert!(refusal(early).ends_with("unfinished"));
    let late = push(&mut finished(&Temp::new(), 1, &[(9, 1)]), &[(9, 2)]);
    assert!(refusal(late).ends_with("already finished"));
}

#[test]
fn damaged_files_are_refused() {
    for (run, reason) in [
        (&[10, 0][..], "run length"),
        (&[10, 1, 10, 0], "unordered run"),
        (&[10, 0, 11, 11], "self child"),
    ] {
        let dir = Temp::new();
        let mut links = empty(&dir, 2, 3);
        push(&mut links, &[(10, 0), (10, 1), (10, 2)]).unwrap();
        fs::write(dir.join("child-run-0-0.bin"), words(run)).unwrap();
        assert!(refusal(links.finish(3)).ends_with(reason));
    }
    let dir = Temp::new();
    let mut links = finished(&dir, 3, &[(10, 0), (11, 1), (12, 2)]);
    let path = dir.join(SPAN_FILE);
    let intact = words(&[10, 0, 1, 11, 1, 1, 12, 2, 1]);
    assert_eq!(fs::read(&path).unwrap(), intact);
    // Any offset or count, a wrong order, tables that miss an end, and a
    // parent without children.
    let counts = (0..72).filter(|at| at % 24 >= 8);
    let flipped = flipped(&intact, counts).map(|bytes| (bytes, 3));
    let swapped = words(&[11, 0, 1, 10, 1, 1, 12, 2, 1]);
    let short = [words(&[10, 1, 2]), words(&[10, 0, 2])].map(|bytes| (bytes, 3));
    let other = [(swapped, 3), (words(&[10, 0, 0]), 0)];
    for (bytes, count) in flipped.chain(short).chain(other) {
        fs::write(&path, &bytes).unwrap();
        links.cache_page = None;
        links.stage = Stage::Ready {
            file: File::open(&path).unwrap(),
            spans: bytes.len() as u64 / 24,
            links: count,
        };
        let refused = refusal(links.span(BasinId(10)));
        assert!(refused.starts_with("corrupt"), "{bytes:?}: {refused}");
        assert!(refusal(links.span(BasinId(10))).ends_with("poisoned"));
    }
}

/// Rows that could not be written are not written when the store closes.
#[test]
fn an_exhausted_budget_ends_the_store() {
    let dir = Temp::new();
    let mut links = empty(&dir, 2, 2);
    links.budget.limit.io_bytes = 0;
    assert!(refusal(push(&mut links, &[(9, 2), (9, 1)])).ends_with("I/O"));
    drop(links);
    assert!(fs::read(dir.join("child-run-0-0.bin")).unwrap().is_empty());
    let mut links = finished(&Temp::new(), 1, &[(9, 1)]);
    links.budget.limit.comparisons = links.budget.work.comparisons;
    assert!(refusal(links.span(BasinId(9))).ends_with("comparisons"));
    assert!(refusal(links.span(BasinId(9))).ends_with("poisoned"));
}
