use super::*;
use crate::orchestrator::tests::fixtures::*;
use crate::temp::Temp;

fn ramp(x: u32, y: u32) -> Cell {
    let [ax, ay] = [x, y].map(|v| i32::try_from(v).unwrap());
    let rain = u16::try_from(x + y).unwrap();
    (ax - 2 * ay, rain, 40_000 - ax - 3 * ay)
}

/// No cell depends on the cache. With one tile per column in it, a scan by
/// rows reads every file once: this budget pays for no second read.
#[test]
fn a_scan_reads_each_tile_once() {
    let dir = Temp::new();
    let mut once = tile_limits(&dir, 2);
    once.io_bytes = 2 * u128::from(once.scratch_bytes);
    let mut reader = tiles(&dir, once, ramp);
    let heights = reader.routing_records().map(|r| r.unwrap().height());
    assert!(heights.eq((0..640 * 640).map(|i| ramp(i % 640, i / 640).0)));
    let again = reader.tile(AreaCoord::new(0, 0));
    assert_eq!(refusal(again), "prepared files exceeded I/O");
    let dir = Temp::new();
    let mut reader = tiles(&dir, tile_limits(&dir, 1), ramp);
    for (x, y) in [(0, 0), (511, 511), (512, 511), (511, 512), (639, 639)] {
        let cell = reader.cell(GlobalCell { x, y }).unwrap();
        let (height, rain) = (cell.height.raw(), cell.annual_rain.raw());
        assert_eq!((height, rain, cell.temperature_base_centi), ramp(x, y));
        assert_eq!(reader.cache.len(), 1);
    }
    assert!(reader.cell(GlobalCell { x: 640, y: 0 }).is_err());
    assert!(reader.cell(GlobalCell { x: 0, y: 640 }).is_err());
}

#[test]
fn a_damaged_tile_is_refused() {
    let dir = Temp::new();
    let mut reader = tiles(&dir, tile_limits(&dir, 1), ramp);
    let path = tile_path(&dir, 3);
    let intact = std::fs::read(&path).unwrap();
    let some = (0..32).chain((32..intact.len()).step_by(997));
    let flipped = flipped(&intact, some).map(|bytes| (bytes, "tile checksum"));
    let resized = [intact[1..].to_vec(), [&intact[..], &[0]].concat()];
    for (bytes, reason) in flipped.chain(resized.map(|bytes| (bytes, "file length"))) {
        std::fs::write(&path, bytes).unwrap();
        let refused = refusal(reader.tile(AreaCoord::new(1, 1)));
        assert_eq!(refused, format!("invalid prepared files: {reason}"));
    }
    std::fs::remove_file(&path).unwrap();
    let missing = refusal(reader.tile(AreaCoord::new(1, 1)));
    assert!(missing.starts_with("prepared I/O on"), "{missing}");
}

#[test]
fn only_a_complete_set_of_tiles_gets_an_index() {
    let dir = Temp::new();
    let mut writer = PreparedWriter::new(&dir, smallest(), tile_limits(&dir, 1)).unwrap();
    let [first, mut second, mut wrong, mut outside] = [(); 4].map(|()| tile(0, ramp));
    second.heights.reverse();
    wrong.valid.boundary.east = true;
    outside.area.x = 2;
    assert!(writer.write(&wrong).is_err() && writer.write(&outside).is_err());
    assert_eq!(std::fs::read_dir(&*dir).unwrap().count(), 0);
    writer.write(&first).unwrap();
    writer.write(&second).unwrap_err();
    let stored = std::fs::read(tile_path(&dir, 0)).unwrap();
    assert_eq!(stored, encode_prepared(&first).unwrap());
    assert!(refusal(writer.finish()).ends_with("incomplete index"));
    assert_eq!(std::fs::read_dir(&*dir).unwrap().count(), 1);
}

#[test]
fn reads_and_cache_are_limited() {
    let ram = |tiles| ram_required(Path::new("/prepared"), smallest(), tiles);
    assert!(ram(0).is_err() && ram(4).is_ok() && ram(5).is_err());
    let dir = Temp::new();
    let mut few = tile_limits(&dir, 1);
    few.tile_queries = 2;
    let mut reader = tiles(&dir, few, ramp);
    let mut read = || reader.tile(AreaCoord::new(0, 0)).map(drop);
    read().and_then(|()| read()).unwrap();
    assert_eq!(refusal(read()), "prepared files exceeded tile queries");
}
