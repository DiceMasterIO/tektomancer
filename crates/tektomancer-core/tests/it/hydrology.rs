//! Shared hydrology: record layouts, the copies areas keep, and the tables.

use crate::{bytes, damage, golden, refused};
use std::io::Cursor;
use tektomancer_core::formats::hydrology::*;
use tektomancer_core::hydrology::*;

/// One of each record: a point is a reach without a step, and a dry basin or
/// an open catchment leaves its optional fields empty.
const RECORDS: &str = "
    lake: 999u64 4000i32 3000i32 1u32 1u8 511u32 10u32 1u8 512u32 11u32 4000i32 2u8 0u64 1u128 0u64
    dry lake: 9u64 -5i32 -6i32 2u32 0u8 0u32 0u32 0u8 0u32 0u32 0i32 0u8 0u64 0u128 0u64
    catchment: 7u64 500u32 10u32 100u32 1u8 55u64 1u8 999u64 1u8 511u32 10u32 1u8 512u32 11u32 4000i32 1u8 5u64 1u8 5u64
    open catchment: 7u64 1u32 2u32 3u32 0u8 0u64 0u8 0u64 0u8 0u32 0u32 0u8 0u32 0u32 0i32 0u8 0u64 3u8 0u64
    crossing: 511u32 10u32 512u32 11u32 512u32 11u32 511u32 10u32 4004u64 7u64 100u32 31536000000u128 1000u64 0u8 4u64
    reach: 4004u64 500u32 0u32 550u32 50u32 4u8 214748365350u64 7u64 100u32 31536000000u128 1000u64
    point: 9223372036854776308u64 500u32 0u32 500u32 0u32 1u8 55u64 7u64 1u32 1261440000u128 40u64
    outflow: 9223372036854776308u64 500u32 0u32 500u32 0u32 3u8 0u64 7u64 1u32 1u128 0u64
    edge: 16909060u32 9u32 16909061u32 10u32 70000u32 230650u32 40u64
    basin: 8u64 1u8 9u64 5u32 6u32 -7i32 10u64 11u64 1u8 3u32 4u32 0u8 0u32 0u32 -7i32 3u8 0u64
    child: 72623859790382856u64
    world: 2u32 1024u32 1536u32 2u32 3u32 10u64 2u64 8u64 3u64 11u64 100u128 40u128 20u128 30u128 10u128 25u128 15u128";

/// The names and layouts of [`RECORDS`].
fn records() -> impl Iterator<Item = (&'static str, &'static str)> {
    let lines = RECORDS.trim().lines();
    lines.map(|line| line.trim().split_once(": ").unwrap())
}

fn layout(name: &str) -> &'static str {
    records().find(|(found, _)| *found == name).unwrap().1
}

fn reason(error: &HydrologyFormatError) -> String {
    error.to_string().replace("invalid hydrology record: ", "")
}

/// Reads and writes a record.
fn rewrite(name: &str, file: &[u8]) -> Result<Vec<u8>, String> {
    fn again<T: FixedRecord>(file: &[u8]) -> Result<Vec<u8>, HydrologyFormatError> {
        encode_record(&decode_record::<T>(file)?)
    }
    let written = match name {
        "lake" | "dry lake" => again::<GlobalLake>(file),
        "catchment" | "open catchment" => again::<AnnualCatchment>(file),
        "crossing" => again::<SharedCrossing>(file),
        "reach" | "point" | "outflow" => again::<GlobalReach>(file),
        "edge" => again::<ChannelEdge>(file),
        "basin" => again::<BasinNodeRow>(file),
        "child" => again::<BasinId>(file),
        _ => again::<HydrologyMetadata>(file),
    };
    written.map_err(|e| reason(&e))
}

#[test]
fn records_keep_their_layout() {
    let damaged = |(name, layout)| {
        let reads = damage(&bytes(layout), |file| rewrite(name, file));
        (String::from(name), reads)
    };
    golden::check("records", records().map(damaged));
}

#[test]
fn contradicting_records_are_refused() {
    let errors = "
        lake | unknown hydrology tag <- 1u8 511u32 > 2u8 511u32, 2u8 0u64 > 5u8 0u64
        lake | terminal account has nonzero payload <- 2u8 0u64 > 2u8 1u64
        lake | empty lake or nonpositive depth <- 1u32 1u8 > 0u32 1u8, 3000i32 > 4000i32
        lake | lake surface exceeds physical spill <- 4000i32 3000i32 > 4001i32 3000i32
        lake | supported outflow lacks reached spill <- 4000i32 3000i32 > 3999i32 3000i32
        lake | annual volume and mean discharge disagree <- 1u128 0u64 > 1u128 1u64
        lake | spill destination is inconsistent <- 512u32 > 513u32, 2u8 0u64 > 3u8 0u64, 2u8 0u64 > 4u8 0u64
        lake | only domain export may omit destination <- 1u8 512u32 11u32 > 0u8 0u32 0u32
        dry lake | absent optional payload is not zero <- 0u8 0u32 > 0u8 1u32
        dry lake | supported outflow lacks reached spill <- 0u128 > 1u128
        catchment | empty catchment <- 100u32 > 0u32
        catchment | inconsistent catchment basin links <- 1u8 55u64 > 0u8 0u64
        catchment | catchment spill destination disagrees <- 1u8 5u64 1u8 5u64 > 1u8 5u64 1u8 6u64
        open catchment | inconsistent catchment basin links <- 0u8 0u64 0u8 > 1u8 1u64 0u8, 0u8 0u64 0u8 0u64 > 0u8 0u64 1u8 1u64
        open catchment | open catchment has closed receiving account <- 3u8 0u64 > 1u8 1u64
        crossing | crossing ID is not canonical neighboring pair <- 511u32 10u32 512u32 11u32 > 512u32 11u32 511u32 10u32, 512u32 > 513u32
        crossing | crossing witness is inconsistent or not cross-area <- 10u32 > 11u32, 511u32 10u32 512u32 11u32 512u32 11u32 511u32 > 510u32 10u32 511u32 11u32 511u32 11u32 510u32, 100u32 > 0u32
        crossing | annual volume and mean discharge disagree <- 1000u64 > 1001u64
        reach | invalid reach geometry or drainage area <- 550u32 50u32 > 500u32 0u32, 100u32 > 0u32
        reach | reach identity disagrees with start <- 4004u64 > 4012u64
        reach | reach junction disagrees with endpoint <- 214748365350u64 > 214748365351u64
        reach | annual volume and mean discharge disagree <- 1000u64 > 999u64
        point | invalid reach geometry or drainage area <- 500u32 0u32 1u8 > 501u32 0u32 1u8
        point | point reach lacks supported basin or domain terminus <- 1u8 55u64 > 2u8 0u64, 1261440000u128 40u64 > 1261439999u128 39u64
        outflow | point reach lacks positive annual flow <- 1u128 > 0u128
        edge | invalid saved channel edge <- 9u32 > 12u32, 40u64 > 39u64, 70000u32 > 0u32, 230650u32 > 0u32
        basin | basin is its own parent <- 9u64 > 8u64
        basin | basin spill below floor <- 6u32 -7i32 > 6u32 -6i32
        basin | empty span offset is not canonical zero <- 11u64 > 0u64
        basin | hydrology size arithmetic overflow <- 10u64 > -1i64
        world | unsupported hydrology model revision <- 2u32 1024u32 > 1u32 1024u32
        world | invalid modeled domain <- 1024u32 > 1023u32, 1536u32 > 1535u32, 3u32 10u64 > 0u32 10u64
        world | land loss exceeds precipitation <- 40u128 > 101u128
        world | annual water balance does not close <- 15u128 > 16u128
        world | hydrology size arithmetic overflow <- 100u128 > -1i128";
    for row in errors.trim().lines() {
        let (name, error) = row.trim().split_once(" | ").unwrap();
        refused(layout(name), |text| rewrite(name, &bytes(text)), error);
    }
}

/// The waters of an area: a lake, its catchment, and a reach that crosses.
const CONTEXT: &str = "ARDACTX4 2u32 1u32 1u32 1u32 1u32
    999u64 4000i32 3000i32 1u32 1u8 511u32 10u32 1u8 512u32 11u32 4000i32 2u8 0u64 1u128 0u64
    7u64 500u32 10u32 100u32 1u8 55u64 1u8 999u64
    1u8 511u32 10u32 1u8 512u32 11u32 4000i32 2u8 0u64 2u8 0u64
    511u32 10u32 512u32 11u32 511u32 10u32 512u32 11u32
    4004u64 7u64 100u32 31536000000u128 1000u64 0u8 72000u64
    4004u64 500u32 0u32 550u32 50u32 0u8 72000u64 7u64 100u32 31536000000u128 1000u64";

/// Counts are checked against the limits and the length before a record is
/// read. A reference may leave the copy, as that to reach 72000 does.
#[test]
fn area_copies_agree_within_themselves() {
    let limits = ContextLimits::default();
    let read = |file: &[u8]| decode_area_context(file, limits);
    let file = bytes(CONTEXT);
    let rewrite = |file: &[u8]| encode_area_context_with_limits(&read(file)?, limits);
    golden::check("context", [("damage".to_owned(), damage(&file, rewrite))]);
    let errors = "bad area hydrology magic <- ARDACTX4 > ARDAHYD4
        unsupported area hydrology model <- 2u32 1u32 > 1u32 1u32
        context length disagrees with counts <- 2u32 1u32 > 2u32 2u32
        hydrology resource limit: area context exceeds declared limits <- 2u32 1u32 > 2u32 -1i32
        reach lacks copied catchment <- 7u64 500u32 > 8u64 500u32
        crossing lacks copied reach <- 4004u64 7u64 > 4005u64 7u64
        crossing disagrees with copied reach <- 4004u64 7u64 > 4004u64 8u64, 7u64 100u32 > 7u64 101u32, 31536000000u128 > 31536000001u128, 0u8 72000u64 > 2u8 0u64";
    refused(
        CONTEXT,
        |text| read(&bytes(text)).map_err(|e| reason(&e)),
        errors,
    );
    let waters = read(&file).unwrap();
    let doubled: [fn(&mut AreaHydrologyContext); 4] = [
        |c| c.lakes.push(c.lakes[0].clone()),
        |c| c.catchments.push(c.catchments[0].clone()),
        |c| c.crossings.push(c.crossings[0].clone()),
        |c| c.reaches.push(c.reaches[0].clone()),
    ];
    for double in doubled {
        let mut waters = waters.clone();
        double(&mut waters);
        let error = encode_area_context_with_limits(&waters, limits).unwrap_err();
        assert_eq!(reason(&error), "context records are not unique ascending");
    }
    let fits = |max_bytes, max_records| {
        let limits = ContextLimits {
            max_bytes,
            max_records,
        };
        let written = encode_area_context_with_limits(&waters, limits);
        [written.is_ok(), decode_area_context(&file, limits).is_ok()]
    };
    let size = file.len() as u64;
    let bounds = [fits(size, 4), fits(size - 1, 4), fits(size, 3)];
    assert_eq!(bounds, [[true; 2], [false; 2], [false; 2]]);
}

/// Water leaves the world, here 1,024 cells square, only over its rim.
#[test]
fn exports_cross_the_rim_of_the_world() {
    let none = "0u8 0u32 0u32 0u8 0u32 0u32 0i32 0u8 0u64";
    let leaves = |outlet: &str, terminal: &str, end: &str| {
        let layout = format!(
            "ARDACTX4 2u32 1u32 1u32 0u32 1u32 999u64 4000i32 3000i32 1u32 {outlet} 0u128 0u64
            7u64 {terminal} 4004u64 500u32 0u32 {end} 7u64 1u32 0u128 0u64"
        );
        let waters = decode_area_context(&bytes(&layout), ContextLimits::default()).unwrap();
        let world = bytes("1024u32 1024u32 2u32 2u32");
        let world = [&bytes("2u32")[..], &world, &[0; 5 * 8 + 7 * 16]].concat();
        let world: HydrologyMetadata = decode_record(&world).unwrap();
        validate_area_context_domain(&waters, world.domain).is_ok()
    };
    let open = |x, y, account| format!("{x}u32 {y}u32 1u32 0u8 0u64 0u8 0u64 {none} {account}");
    let (terminal, end) = (open(5, 6, "2u8 0u64"), "550u32 50u32 2u8 0u64");
    assert!(leaves(none, &terminal, end));
    let rim = [(0, 9), (9, 0), (1_023, 9), (9, 1_023)];
    for (x, y) in rim.into_iter().chain([(9, 9), (9, 1_024)]) {
        let over = format!("1u8 {x}u32 {y}u32 0u8 0u32 0u32 4000i32 3u8 0u64");
        let ways = [
            leaves(&over, &terminal, end),
            leaves(none, &open(x, y, "3u8 0u64"), end),
            leaves(none, &terminal, &format!("{x}u32 {y}u32 3u8 0u64")),
        ];
        assert_eq!(ways, [rim.contains(&(x, y)); 3], "{x},{y}");
    }
}

/// Tables stream one record at a time, in the order of their keys.
#[test]
fn tables_keep_their_layout_and_order() {
    let second = layout("reach").replacen("4004", "4005", 1);
    let table = format!(
        "ARDAHYD4 5u32 69u32 2u64 138u64 {} {second}",
        layout("reach")
    );
    let read = |file: &[u8], max_bytes, max_records| {
        let mut rows =
            TableReader::<_, GlobalReach>::open(Cursor::new(file), max_bytes, max_records)?;
        assert!(rows.read_at(rows.count()).is_err());
        let mut held = Vec::new();
        while let Some(row) = rows.next_record()? {
            held.push(row);
        }
        Ok::<_, HydrologyFormatError>(held)
    };
    let write = |rows: &[GlobalReach], count| {
        let mut writer = TableWriter::create(Vec::new(), count)?;
        rows.iter().try_for_each(|row| writer.write_record(row))?;
        writer.finish()
    };
    let file = bytes(&table);
    let reads = damage(&file, |file| write(&read(file, 170, 2)?, 2));
    golden::check("table", [("damage".to_owned(), reads)]);
    let errors = "bad hydrology table magic <- ARDAHYD4 > ARDACTX4
        unknown hydrology tag <- 5u32 > 7u32, 5u32 > 10u32
        wrong hydrology table schema <- 5u32 > 6u32
        table count/size disagree <- 69u32 > 70u32
        hydrology size arithmetic overflow <- 2u64 > 1152921504606846976u64
        table keys are not unique ascending <- 4005u64 > 4004u64";
    refused(
        &table,
        |text| read(&bytes(text), 170, 2).map_err(|e| reason(&e)),
        errors,
    );
    let rows = read(&file, 170, 2).unwrap();
    assert!(read(&file, 169, 2).is_err() && read(&file, 170, 1).is_err());
    let twice = [rows[0].clone(), rows[0].clone()];
    let error = |rows: &[GlobalReach], count| reason(&write(rows, count).unwrap_err());
    assert_eq!(error(&rows, 1), "more rows than declared");
    assert_eq!(error(&rows, 3), "fewer rows than declared");
    assert_eq!(error(&twice, 2), "table keys are not unique ascending");
    assert_eq!(error(&[], u64::MAX), "hydrology size arithmetic overflow");
    assert!(TableWriter::<_, HydrologyMetadata>::create(Vec::new(), 2).is_err());
    // Children follow their parent's span, so their table has no key order.
    let children = Cursor::new(bytes("ARDAHYD4 3u32 8u32 2u64 16u64 3u64 2u64"));
    let mut rows = TableReader::<_, BasinId>::open(children, 48, 2).unwrap();
    let ids = [(); 3].map(|()| rows.next_record().unwrap().map(|id| id.0));
    assert_eq!(ids, [Some(3), Some(2), None]);
    let spans = [(0, 10), (0, 0), (9, 1), (9, 2), (1, 0), (u64::MAX, 1)];
    let inside =
        spans.map(|(offset, count)| TableSpan { offset, count }.validate_total(10).is_ok());
    assert_eq!(inside, [true, true, true, false, false, false]);
}
