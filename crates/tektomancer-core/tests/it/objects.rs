//! Area objects: the four sections of `objects.bin` and the ties between an
//! area's rivers and lakes and the global records it copies.

use crate::{bytes, damage, golden, refused};
use tektomancer_core::formats::objects::*;
use tektomancer_core::{AreaObjects, FormatError, Terminus};

/// Sections `kind records: body`. River 1 joins river 2, which ends in lake
/// 99, held in two pieces; 3 is a point in a dry basin, 4 parts into two
/// reaches at a junction, and 5 leaves the world.
const OBJECTS: &str = "1 5:
    4u64 1u32 1u8 80000u32 4294967303u64 2u32 0u8 2u32 0u16 1u16 0u16 0u16
    4u64 2u32 2u8 80000u32 4294967303u64 0u32 2u8 3u32 0u16 0u16 1u16 0u16 2u16 1u16
    9223372079804448778u64 3u32 1u8 40u32 1000u64 0u32 4u8 1u32 10u16 10u16
    687194767524u64 4u32 1u8 40u32 1000u64 0u32 5u8 1u32 20u16 20u16
    9223372101279285278u64 5u32 1u8 40u32 1000u64 0u32 3u8 1u32 30u16 15u16
    | 2 2:
    99u64 7u32 3000i32 1u32 0u8 0u16 0u16 1u32 2u16 1u16
    99u64 8u32 3000i32 1u32 1u8 3u16 1u16 1u32 3u16 1u16
    | 3 2:
    0u32 0u32 1u32 0u32 80000u32 80000u32 4294967303u64
    0u32 1u32 0u32 0u32 80000u32 80000u32 4294967303u64
    | 4 1:
    ARDACTX4 2u32 1u32 2u32 0u32 6u32
    99u64 3000i32 2999i32 2u32 1u8 3u32 1u32 1u8 4u32 1u32 3000i32 2u8 0u64 1u128 0u64
    5u64 2u32 1u32 9u32 1u8 99u64 1u8 99u64 1u8 3u32 1u32 1u8 4u32 1u32 3000i32 2u8 0u64 2u8 0u64
    6u64 10u32 10u32 1u32 1u8 55u64 0u8 0u64 1u8 10u32 10u32 1u8 11u32 10u32 5000i32 2u8 0u64 2u8 0u64
    4u64 0u32 0u32 2u32 1u32 2u8 0u64 5u64 9u32 135446088867408000u128 4294967303u64
    687194767524u64 20u32 20u32 21u32 20u32 4u8 85899345941u64 5u64 9u32 31536000000u128 1000u64
    687194767532u64 21u32 20u32 22u32 20u32 2u8 0u64 5u64 9u32 1u128 0u64
    687194767535u64 21u32 20u32 22u32 21u32 2u8 0u64 5u64 9u32 1u128 0u64
    9223372079804448778u64 10u32 10u32 10u32 10u32 1u8 55u64 5u64 9u32 31536000000u128 1000u64
    9223372101279285278u64 30u32 15u32 30u32 15u32 3u8 0u64 5u64 9u32 31536000000u128 1000u64";

/// The file of these sections, with their lengths.
fn file(sections: &str) -> Vec<u8> {
    let sections: Vec<_> = sections.split('|').map(str::trim).collect();
    let mut out = bytes(&format!("ARDAOBJ\0 {}u16", sections.len()));
    for section in sections {
        let (head, body) = section.split_once(':').unwrap();
        let (kind, records) = head.split_once(' ').unwrap();
        let body = bytes(body);
        out.extend(bytes(&format!("{kind}u16 {records}u32 {}u32", body.len())));
        out.extend(body);
    }
    out
}

fn read(file: &[u8]) -> Result<AreaObjects, FormatError> {
    decode_objects("objects.bin", file)
}

#[test]
fn objects_keep_their_layout() {
    let file = file(OBJECTS);
    let objects = read(&file).unwrap();
    let (river, lake) = (&objects.rivers[1], &objects.lakes[1]);
    let end = (river.feeds, river.ends, river.order, river.width_dm);
    assert_eq!(end, (None, Terminus::Lake, 2, 80_000));
    let outlet = (lake.id, lake.depth_mm, lake.outlet);
    assert_eq!(outlet, (8, 1, Some(lake.cells[0])));
    let rewrite = |file: &[u8]| encode_objects(&read(file).map_err(drop)?).map_err(drop);
    golden::check("objects", [("damage".to_owned(), damage(&file, rewrite))]);
    let empty = encode_objects(&AreaObjects::empty()).unwrap();
    assert_eq!(read(&empty).unwrap(), AreaObjects::empty());
    assert_eq!(empty.len(), 78);
}

/// Every section is read within its own length, and one of an unknown kind
/// is skipped.
#[test]
fn sections_are_complete_ordered_and_bounded() {
    let sections: Vec<_> = OBJECTS.split('|').collect();
    let error = |sections: &[&str]| read(&file(&sections.join("|"))).unwrap_err().to_string();
    for missing in 0..4 {
        let mut rest = sections.clone();
        rest.remove(missing);
        let expected = format!("required area object section {} is missing", missing + 1);
        assert_eq!(error(&rest), format!("objects.bin: {expected}"));
    }
    let unordered = "objects.bin: area object section tags are duplicated or unordered";
    assert_eq!(error(&[sections[1], sections[0]]), unordered);
    assert_eq!(error(&[sections[0], sections[0]]), unordered);
    let newer = format!("{OBJECTS} | 999 4294967295: 1u8 2u8");
    assert_eq!(read(&file(&newer)).unwrap(), read(&file(OBJECTS)).unwrap());
    let wrong = read(b"ARDACOB\0").unwrap_err().to_string();
    assert_eq!(wrong, "objects.bin is not a tektomancer objects layer");
    let errors = "area object limit: river record count <- 1 5: > 1 262145:
        area object limit: lake record count <- 2 2: > 2 262145:
        area object limit: channel edge count <- 3 2: > 3 262145:
        section truncated at 20: needs 272 bytes, has 202 <- 1 5: > 1 8:
        trailing bytes in area objects section or container <- 1 5: > 1 4:
        invalid area objects: channel section count/length mismatch <- 3 2: > 3 1:
        invalid area objects: global context section must have exactly one record <- 4 1: > 4 2:
        area object limit: empty or oversized local cell list <- 0u8 2u32 0u16 > 0u8 0u32 0u16, 0u8 2u32 0u16 > 0u8 262145u32 0u16
        section truncated at 218: needs 8 bytes, has 4 <- 1u32 30u16 15u16 > 2u32 30u16 15u16
        section truncated at 294: needs 8 bytes, has 4 <- 1u32 3u16 1u16 > 2u32 3u16 1u16
        invalid area objects: cell coordinate leaves 512-square area <- 10u16 10u16 > 512u16 10u16
        unknown river terminus tag 6 <- 2u32 0u8 > 2u32 6u8
        unknown lake outlet tag 2 <- 1u32 1u8 3u16 > 1u32 2u8 3u16
        invalid area objects: lake outlet leaves area <- 1u8 3u16 1u16 > 1u8 3u16 512u16
        invalid area objects: absent lake outlet has nonzero coordinates <- 0u8 0u16 0u16 1u32 > 0u8 0u16 1u16 1u32
        unknown hydrology tag <- 2u32 1u8 3u32 > 2u32 2u8 3u32";
    let read =
        |text: &str| read(&file(text)).map_err(|e| e.to_string().replace("objects.bin: ", ""));
    refused(OBJECTS, read, errors);
}

/// Local rivers and lakes agree with each other and with the records the
/// area copied.
#[test]
fn contradicting_objects_are_refused() {
    let errors = "river IDs are not unique ascending <- 4u64 2u32 2u8 > 4u64 1u32 2u8
        lake IDs are not unique ascending <- 99u64 8u32 > 99u64 7u32
        channel edges are not unique canonical pairs <- 0u32 1u32 0u32 0u32 80000u32 > 0u32 0u32 1u32 0u32 80000u32
        invalid local river fields <- 4u64 1u32 > 4u64 0u32, 1u32 1u8 80000u32 > 1u32 0u8 80000u32, 1u32 1u8 80000u32 > 1u32 1u8 0u32, 40u32 1000u64 > 40u32 39u64
        local river discharge disagrees with global authority <- 40u32 1000u64 > 40u32 1001u64
        river lacks copied global reach <- 4u64 1u32 > 9u64 1u32
        river course repeats a cell <- 2u16 1u16 > 0u16 0u16
        river course is not contiguous D8 <- 2u16 1u16 > 3u16 1u16, 2u16 1u16 > 2u16 2u16
        point course does not own its source cell <- 1u32 10u16 10u16 > 1u32 11u16 10u16, 1u32 10u16 10u16 > 1u32 10u16 11u16
        point course terminus disagrees with global authority <- 4u8 1u32 > 2u8 1u32
        basin terminus lacks physical basin destination <- 2u8 3u32 > 4u8 3u32
        basin terminus lacks copied dry physical basin <- 55u64 0u8 > 56u64 0u8
        divergence lacks junction destination <- 2u8 3u32 > 5u8 3u32
        divergence course does not own its source cell <- 1u32 20u16 20u16 > 1u32 21u16 20u16
        junction reach identity overflow <- 21u32 20u32 4u8 85899345941u64 > 21u32 536870912u32 4u8 2305843009213693973u64
        divergence outgoing reach is not a real source at its junction <- 2u8 0u64 5u64 9u32 1u128 > 2u8 0u64 5u64 9u32 0u128
        divergence lacks multiple copied outgoing reaches <- 687194767535u64 21u32 > 687194767543u64 22u32
        feeds names a missing local river <- 2u32 0u8 2u32 > 9u32 0u8 2u32
        river feeds itself <- 2u32 0u8 2u32 > 1u32 0u8 2u32
        junction lacks local feeds target <- 2u32 0u8 2u32 > 0u32 0u8 2u32
        non-junction carries local feeds target <- 0u32 2u8 3u32 > 1u32 2u8 3u32
        local feeds connection is not adjacent <- 0u16 1u16 0u16 0u16 > 5u16 5u16 5u16 6u16
        local river feeds cycle <- 0u32 2u8 3u32 0u16 0u16 1u16 0u16 2u16 1u16 > 1u32 0u8 3u32 0u16 0u16 1u16 0u16 1u16 1u16
        invalid local lake identity or membership <- 99u64 7u32 > 99u64 0u32
        lake lacks copied global lake <- 99u64 7u32 > 98u64 7u32
        local lake level disagrees with exact global surface <- 7u32 3000i32 > 7u32 3001i32
        local depth exceeds global maximum <- 3000i32 1u32 > 3000i32 2u32
        global lake without supported annual outflow has local outlet <- 1u128 0u64 > 0u128 0u64
        lake members are not unique row-major cells <- 1u32 2u16 1u16 > 2u32 3u16 1u16 2u16 1u16
        local lake memberships overlap <- 1u32 3u16 1u16 > 1u32 2u16 1u16
        local fragments exceed global wet membership <- 2999i32 2u32 > 2999i32 1u32";
    let reason = |e: FormatError| {
        e.to_string()
            .replace("objects.bin: invalid area objects: ", "")
    };
    refused(OBJECTS, |text| read(&file(text)).map_err(reason), errors);
    // The writer checks what the reader does.
    let mut objects = read(&file(OBJECTS)).unwrap();
    objects.rivers[0].feeds = None;
    let error = encode_objects(&objects).unwrap_err().to_string();
    assert!(error.ends_with("junction lacks local feeds target"));
    objects.rivers[0].course.clear();
    let error = encode_objects(&objects).unwrap_err().to_string();
    assert_eq!(error, "area object limit: empty or oversized river course");
}

/// Its branches run to the eight neighbours and, as a point, out of the world.
#[test]
fn a_divergence_has_two_to_nine_branches() {
    let steps = "20u32 19u32 21u32 19u32 22u32 19u32 20u32 20u32 22u32 20u32 20u32 21u32 21u32 21u32 22u32 21u32";
    let steps: Vec<_> = steps.split(' ').collect();
    let (before, after) = OBJECTS.split_once("687194767532u64").unwrap();
    let (_, after) = after.split_once("9223372079804448778u64 10u32").unwrap();
    let fits = |branches: usize, point: &str| {
        let count = 4 + branches + usize::from(!point.is_empty());
        let mut text = before.replacen("0u32 6u32", &format!("0u32 {count}u32"), 1);
        for (id, to) in (687_194_767_528_u64..).zip(steps.chunks(2)).take(branches) {
            text += &format!(
                "{id}u64 21u32 20u32 {} {} 2u8 0u64 5u64 9u32 1u128 0u64 ",
                to[0], to[1]
            );
        }
        let point = format!("9223372079804448778u64 10u32{after} {point}");
        read(&file(&(text + &point))).is_ok()
    };
    let at = "9223372122754121749u64 21u32 20u32 21u32 20u32";
    let out = format!("{at} 3u8 0u64 5u64 9u32 1u128 0u64");
    let basin = format!("{at} 1u8 55u64 5u64 9u32 31536000000u128 1000u64");
    let accepted = [(8, &*out), (8, ""), (1, &out)].map(|(n, point)| fits(n, point));
    let refused = [(0, &*out), (1, ""), (8, &basin)].map(|(n, point)| fits(n, point));
    assert_eq!((accepted, refused), ([true; 3], [false; 3]));
}

/// Reader and writer keep the same limits, and check them before they
/// allocate.
#[test]
fn objects_beyond_a_limit_are_refused() {
    let file = file(OBJECTS);
    let objects = read(&file).unwrap();
    let fits = |shrink: fn(&mut ObjectsLimits)| {
        let mut l = ObjectsLimits::default();
        (l.max_bytes, l.max_sections, l.max_rivers) = (file.len(), 4, 5);
        (l.max_lakes, l.max_channel_edges, l.max_course_cells) = (2, 2, 8);
        (l.max_lake_cells, l.context.max_records) = (2, 9);
        shrink(&mut l);
        let written = encode_objects_with_limits(&objects, l).is_ok();
        let read = decode_objects_with_limits("objects.bin", &file, l).is_ok();
        [written, read]
    };
    assert_eq!(fits(|_| ()), [true; 2]);
    let shrinks: [fn(&mut ObjectsLimits); 8] = [
        |l| l.max_bytes -= 1,
        |l| l.max_sections -= 1,
        |l| l.max_rivers -= 1,
        |l| l.max_lakes -= 1,
        |l| l.max_channel_edges -= 1,
        |l| l.max_course_cells -= 1,
        |l| l.max_lake_cells -= 1,
        |l| l.context.max_records -= 1,
    ];
    assert_eq!(shrinks.map(fits), [[false; 2]; 8]);
}
