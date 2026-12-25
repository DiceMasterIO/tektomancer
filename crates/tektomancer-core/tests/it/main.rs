//! What `tektomancer-core` promises: the stored formats, and the rules all crates share.
#![allow(clippy::unwrap_used)]

#[path = "../../../../tests/support/golden.rs"]
mod golden;
#[path = "../../../../tests/support/temp.rs"]
mod temp;

mod hydrology;
mod layers;
mod objects;
mod rules;
mod terrain;

/// The bytes of a layout: little-endian numbers such as `7u16 -3i32`, and
/// words as they are.
fn bytes(layout: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for word in layout.split_whitespace() {
        let Some((number, bits)) = word.split_once(['u', 'i']) else {
            out.extend(word.bytes());
            continue;
        };
        let size = bits.parse::<usize>().unwrap() / 8;
        out.extend(&number.parse::<i128>().unwrap().to_le_bytes()[..size]);
    }
    out
}

/// Checks lines `error <- old > new, old > new`: with its first `old`
/// replaced by `new`, the text is refused with that error.
fn refused<T, E: ToString>(text: &str, read: impl Fn(&str) -> Result<T, E>, rows: &str) {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut wrong = Vec::new();
    for (error, changes) in rows
        .trim()
        .lines()
        .map(|row| row.trim().split_once(" <- ").unwrap())
    {
        for change in changes.split(", ") {
            let (old, new) = change.split_once(" > ").unwrap();
            assert!(text.contains(old), "{change}");
            let found = read(&text.replacen(old, new, 1)).err();
            let found = found.map_or("accepted".to_owned(), |e| e.to_string());
            if found != error {
                wrong.push(format!("{change}: {found}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// How damaged copies of a file read, one with a byte more and those with one
/// bit flipped: not at all (0), as what they hold (1) or as a part of it (2),
/// which only a format that ignores further bytes may do. No prefix reads.
/// `rewrite` reads a copy and writes it again.
fn damage<E>(file: &[u8], rewrite: impl Fn(&[u8]) -> Result<Vec<u8>, E>) -> Vec<u8> {
    let read = |copy: &[u8]| match rewrite(copy) {
        Err(_) => 0,
        Ok(again) if again == copy => 1,
        Ok(_) => 2,
    };
    assert_eq!(read(file), 1);
    for end in 0..file.len() {
        assert_eq!(read(&file[..end]), 0, "{end} bytes");
    }
    let mut reads = vec![read(&[file, &[0]].concat())];
    let mut copy = file.to_vec();
    for bit in 0..file.len() * 8 {
        copy[bit / 8] ^= 1 << (bit % 8);
        reads.push(read(&copy));
        copy[bit / 8] ^= 1 << (bit % 8);
    }
    assert!(reads[0] == 2 || !reads.contains(&2));
    reads
}
