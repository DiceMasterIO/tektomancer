//! Fixed-width private rows: each decodes to what was encoded, and a row that
//! names something impossible is refused even when its checksum is right.
use super::*;
use crate::hydrology::hierarchy::{ElderDeath, ElderLink, NodeRow, PendingSpill, UnionRow};
use crate::hydrology::mst::io::{minimum, minimum_bytes};
use crate::hydrology::private_rows::{self as rows, RowError};
use crate::hydrology::saddles::Node;
use crate::hydrology::scratch::checksum;
use tektomancer_core::hydrology::{JunctionId, ReachId, ReceivingAccount, SpillConnection};

/// The domain of 8 by 3 cells the rows here belong to.
fn domain() -> Extent {
    Extent::new(8, 3).unwrap()
}

/// Byte 12 is the receiver: a direction, 8 closed, 9 marine, 10 the rim, 255
/// none. Byte 13 flags marine and visited cells.
#[test]
fn a_routing_record_must_be_possible() {
    let fresh = CellRecord::prepared(-7, false).encode();
    assert_eq!(fresh[..4], [249, 255, 255, 255]);
    assert_eq!(fresh[4..], [[255; 4], [255; 4], [255, 0, 0, 0]].concat());
    // Rank 23, owner 23, receiver east, visited, at the first cell.
    let mut row = fresh;
    row[4..].copy_from_slice(&[23, 0, 0, 0, 23, 0, 0, 0, 4, 2, 0, 0]);
    let record = CellRecord::decode(row, domain(), cell(0)).unwrap();
    let east = Some(Receiver::Cell(cell(1)));
    assert_eq!(record.receiver(domain(), cell(0)), east);
    assert_eq!(record.owner(), Some(cell(23)));
    assert_eq!((record.height(), record.encode()), (-7, row));
    let decode = |(row, at): &mut ([u8; 16], u32)| {
        CellRecord::decode(*row, domain(), cell(*at)).ok_or("impossible")
    };
    let changes = changes! { r: ([u8; 16], u32) =>
        "impossible": r.0[4] = 24, r.0[8] = 24, r.0[14] = 1, r.0[15] = 1, r.0[13] = 4,
            r.0[12] = 3, r.1 = 7, r.0[12] = 9, (r.0[12], r.1) = (10, 9), r.0[12] = 11,
            r.0[12] = 254;
        "": r.0[12] = 8, r.0[12] = 10, r.0[12] = 255, (r.0[12], r.1) = (3, 7), r.0[13] = 3;
    };
    refuses(&(row, 0), decode, changes);
}

#[test]
fn a_saddle_must_be_canonical() {
    let closed = |raw| Node::Closed(cell(raw));
    let inner = Saddle {
        left: closed(1),
        right: closed(3),
        sill_mm: 0x01_02_03_04,
        from: cell(9),
        to: Some(cell(2)),
    };
    let mut rim = inner;
    (rim.right, rim.from, rim.to) = (Node::Exterior, cell(8), None);
    let decode = |s: &mut Saddle| match Saddle::decode(s.encode(), domain()) {
        Some(read) if read == *s && s.is_canonical(domain()) => Ok(()),
        None if !s.is_canonical(domain()) => Err("not canonical"),
        _ => panic!("{s:?} is read differently"),
    };
    let changes = changes! { s: Saddle =>
        "not canonical": s.left = s.right, s.right = Node::Closed(cell(24)), s.from = cell(24),
            s.to = Some(cell(24)), s.to = Some(cell(3)), s.to = Some(s.from), s.to = None;
        "": s.right = Node::Exterior;
    };
    refuses(&inner, decode, changes);
    let changes = changes! { s: Saddle =>
        "not canonical": s.left = Node::Exterior, s.from = cell(24), s.from = cell(9),
            s.right = Node::Closed(cell(3));
    };
    refuses(&rim, decode, changes);
    let mut row = inner.encode();
    row[20] = 1;
    assert_eq!(Saddle::decode(row, domain()), None);
}

/// Checks a sealed row: it is read as written, no byte and no length can
/// change unnoticed, and under a right checksum each `byte=value` is refused
/// for the reason its line of `wrong` begins with.
fn sealed<T, const N: usize>(
    row: T,
    encode: impl Fn(T) -> Result<[u8; N], RowError>,
    decode: impl Fn(&[u8]) -> Result<T, RowError>,
    wrong: &str,
) {
    let whole = encode(row).unwrap();
    assert_eq!(encode(decode(&whole).unwrap()).unwrap(), whole);
    for i in 0..N {
        let mut bad = whole;
        bad[i] ^= 1;
        assert!(decode(&bad).is_err(), "byte {i}");
    }
    assert!(decode(&whole[1..]).is_err() && decode(&[]).is_err());
    for line in wrong.lines() {
        let (why, cases) = line.trim().split_once(": ").unwrap();
        for case in cases.split(' ') {
            let mut bad = whole;
            for edit in case.split('+') {
                let (at, value) = edit.split_once('=').unwrap();
                bad[at.parse::<usize>().unwrap()] = value.parse().unwrap();
            }
            let sum = checksum(&bad[..N - 8]).to_le_bytes();
            bad[N - 8..].copy_from_slice(&sum);
            let refused = refusal(decode(&bad));
            assert!(refused.ends_with(why), "{why} {case}: {refused}");
        }
    }
}

#[test]
fn a_minimum_is_sealed() {
    let (at, floor_mm) = (cell(4), i32::MIN);
    let decode = |b: &[u8]| minimum(b, domain()).map_err(|_| RowError("extent"));
    let row = Minimum { at, floor_mm };
    sealed(row, |m| Ok(minimum_bytes(m)), decode, "extent: 0=24");
}

/// The fresh exterior in the last slot.
pub(super) fn exterior(slot: u64) -> UnionRow {
    UnionRow {
        minimum: None,
        parent: slot,
        rank: 0,
        joined_at: None,
        component: None,
        event: None,
        event_base: None,
        elder: slot,
        elder_death: None,
    }
}

/// Slot 0 of three minima and the exterior, joined to slot 3 at 5 mm.
#[test]
fn a_union_row_must_be_possible() {
    let spill = PendingSpill {
        from: cell(9),
        to: Some(cell(2)),
        sill_mm: 5,
        source_base: 4,
    };
    let (at, floor_mm, parent) = (cell(9), -3, Some(BasinId(1)));
    let row = UnionRow {
        minimum: Some(Minimum { at, floor_mm }),
        parent: 3,
        rank: 63,
        joined_at: Some(5),
        component: Some(4),
        event: Some(5),
        event_base: Some(4),
        elder: 3,
        elder_death: Some(ElderDeath { parent, spill }),
    };
    let encode = |u| rows::encode_union(u, domain(), 0, 4, 5);
    let decode = |b: &[u8]| rows::decode_union(b, domain(), 0, 4, 5);
    let wrong = "union initialized tag: 0=2
        tag: 1=2 55=2
        minimum extent: 2=24
        absent minimum payload: 1=0
        union identity/root: 10=4 10=0 18=64 47=4 1=0+2=0+6=0+7=0+8=0+9=0 19=0+20=0
        absent payload: 19=0 24=0 33=0 38=0 56=0
        index range: 25=5 39=5
        base lacks event: 33=0+34=0
        absent death payload: 55=0
        elder death lacks spill: 65=0+66=0+70=0+71=0+75=0+79=0
        elder parent identity: 64=128 57=1+61=1
        absent spill payload: 65=0
        absent endpoint payload: 70=0
        spill source extent: 66=24
        spill target extent: 71=24
        source component range: 79=5
        spill adjacency: 71=3
        missing target away from rim: 70=0+71=0
        reserved padding: 87=1";
    sealed(row, encode, decode, wrong);
    // The exterior comes last and has no minimum; alone when nothing is closed.
    let mut outer = exterior(0);
    let slot = |u, at, slots| rows::encode_union(u, domain(), at, slots, 5).is_ok();
    let slots = [(0, 1), (1, 1), (0, 2), (0, 0)].map(|(at, n)| slot(outer, at, n));
    assert_eq!(slots, [true, false, false, false]);
    outer.elder_death = row.elder_death;
    assert!(!slot(outer, 0, 1));
}

/// Node 1 of three leaves and two joins.
#[test]
fn a_node_row_must_be_possible() {
    let spill = PendingSpill {
        from: cell(8),
        to: None,
        sill_mm: 5,
        source_base: 1,
    };
    let row = NodeRow {
        anchor: place(1, 1),
        floor_mm: 5,
        birth_mm: 5,
        leaf: true,
        parent: Some(4),
        spill: Some(spill),
        id: Some(BasinId(1 << 32 | 1)),
        retained_parent: Some(4),
    };
    let encode = |n| rows::encode_node(n, domain(), 1, 3, 5);
    let decode = |b: &[u8]| rows::decode_node(b, domain(), 1, 3, 5);
    let wrong = "node initialized tag: 0=0
        tag: 17=2
        node identity/floor: 17=0 1=8 9=6 9=4
        absent payload: 18=0 49=0
        index range: 19=5 59=5
        parent order: 19=1 59=1
        parent lacks spill: 27=0+28=0+37=0+41=0
        spill below birth: 37=4
        final ID namespace: 57=128
        reserved padding: 71=1";
    sealed(row, encode, decode, wrong);
    let mut join = row;
    (join.leaf, join.floor_mm) = (false, 1);
    let mut slot = |at, id| {
        join.id = Some(BasinId(id));
        rows::encode_node(join, domain(), at, 3, 5).is_ok()
    };
    let slots = [slot(3, 1 << 63), slot(3, 7), slot(5, 1 << 63)];
    assert_eq!(slots, [true, false, false]);
}

/// Elders are only written: their rows are checked before they are encoded.
#[test]
fn an_elder_row_must_be_possible() {
    let spill = SpillConnection {
        from: place(1, 1),
        to: Some(place(2, 0)),
        sill: HeightMm::new(-9),
        receiving: ReceivingAccount::Lake(BasinId(3)),
    };
    let row = ElderLink {
        leaf: BasinId(1),
        elder_parent: Some(BasinId(3)),
        spill,
    };
    let changes = changes! { r: ElderLink =>
        "elder coordinate extent": r.leaf = BasinId(8), r.elder_parent = Some(BasinId(3 << 32)),
            r.spill.from.y = 3, r.spill.to = Some(place(8, 0));
        "elder spill/core contract": r.spill.to = None;
        "self receiving elder": r.spill.receiving = ReceivingAccount::Lake(r.leaf);
        "elder export away from rim": (r.spill.to, r.spill.receiving) =
            (None, ReceivingAccount::DomainExport);
        "": (r.spill.from, r.spill.to, r.spill.receiving) =
            (place(0, 1), None, ReceivingAccount::DomainExport);
    };
    refuses(&row, |r| rows::encode_elder(*r, domain()), changes);
    let tag = |receiving| {
        let mut row = row;
        row.spill.receiving = receiving;
        rows::encode_elder(row, domain()).unwrap()[38..40].to_vec()
    };
    use ReceivingAccount::{Junction, Lake, Reach, Sea};
    let dry = Junction(JunctionId::at(place(2, 0)));
    let tags = [Reach(ReachId(7)), Lake(BasinId(7)), Sea, dry].map(tag);
    assert_eq!(tags, [[0, 7], [1, 7], [2, 0], [4, 2]]);
}
