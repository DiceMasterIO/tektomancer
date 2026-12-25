//! The fine terrain file: its layout, its checksum, and reading it by rows.

use crate::{bytes, damage, refused, temp::Temp};
use std::io::{self, Cursor, Seek, SeekFrom, Write};
use tektomancer_core::TerrainPoint;
use tektomancer_core::{
    HeightMm, TerrainField, TerrainFileError, TerrainFileReader, TerrainFileWriter,
};

/// The reader holds two rows and a buffer of 64 KiB to verify the file.
const BUDGET: u64 = 65_536 + 2 * 4 * 4;
const ORIGIN: TerrainPoint = TerrainPoint {
    x_um: -91,
    y_um: 23,
};
const LAYOUT: &str = "ARDATERR 1u16 0u16 1u32 -91i64 23i64 7u32 4u32 3u32 0u32 48u64";
const HEIGHTS: &str = "-9i32 0i32 7i32 12i32 5i32 -2i32 21i32 -14i32 17i32 8i32 -31i32 4i32";

/// A signed file with this header.
fn file(header: &str) -> Vec<u8> {
    let (header, heights) = (bytes(header), bytes(HEIGHTS));
    let digest = blake3::hash(&[&header[..], &heights].concat());
    [&header[..], digest.as_bytes(), &heights].concat()
}

fn heights() -> Vec<HeightMm> {
    let heights = bytes(HEIGHTS);
    let rows = heights.as_chunks::<4>().0.iter();
    rows.map(|h| HeightMm::new(i32::from_le_bytes(*h)))
        .collect()
}

fn write<W: Write + Seek>(to: W, rows: &[&[HeightMm]]) -> Result<W, TerrainFileError> {
    let mut writer = TerrainFileWriter::new(to, ORIGIN, 7, 4, 3)?;
    rows.iter().try_for_each(|row| writer.write_row(row))?;
    writer.finish()
}

fn open(file: &[u8]) -> Result<TerrainFileReader<Cursor<&[u8]>>, TerrainFileError> {
    TerrainFileReader::open(Cursor::new(file), BUDGET)
}

/// The digest covers the header and every height, so no bit may differ.
#[test]
fn terrain_files_keep_their_layout() {
    let signed = file(LAYOUT);
    let heights = heights();
    let rows: Vec<_> = heights.chunks(4).collect();
    let written = write(Cursor::new(Vec::new()), &rows).unwrap();
    assert_eq!(written.into_inner(), signed);
    let reads = damage(&signed, |file| open(file).map(|_| file.to_vec()));
    assert!(!reads.contains(&1));
    let errors = "invalid terrain header: magic <- ARDATERR > ARDASHOR
        unsupported terrain format version 2.0 <- 1u16 0u16 > 2u16 0u16
        unsupported terrain format version 1.1 <- 1u16 0u16 > 1u16 1u16
        invalid terrain header: not finalized <- 0u16 1u32 > 0u16 0u32
        invalid terrain geometry: terrain grid spacing must be positive <- 7u32 4u32 > 0u32 4u32
        invalid terrain header: reserved <- 3u32 0u32 > 3u32 1u32
        terrain payload length does not match file length <- 3u32 0u32 > 2u32 0u32, 48u64 > 49u64, 3u32 0u32 48u64 > 4u32 0u32 64u64";
    refused(LAYOUT, |header| open(&file(header)).map(drop), errors);
    assert!(TerrainFileReader::open(Cursor::new(&signed), BUDGET - 1).is_err());
}

/// Whatever row the reader still holds, it answers as the field in memory.
#[test]
fn the_reader_samples_like_the_field() {
    let signed = file(LAYOUT);
    let mut reader = open(&signed).unwrap();
    let field = TerrainField::new(ORIGIN, 7, 4, 3, heights()).unwrap();
    let shape = (reader.spacing_um(), reader.width(), reader.height());
    assert_eq!((reader.origin(), shape), (ORIGIN, (7, 4, 3)));
    for y_um in [23, 37, 26, 30, 24, 37, 22, 38] {
        for x_um in -92..=-69 {
            let at = TerrainPoint { x_um, y_um };
            assert_eq!(reader.sample(at).unwrap(), field.sample(at), "{at:?}");
        }
    }
    // Longer than the buffer the checksum is taken with.
    let origin = TerrainPoint { x_um: 0, y_um: 0 };
    let mut writer = TerrainFileWriter::new(Cursor::new(Vec::new()), origin, 1, 200, 90).unwrap();
    let row = |y: i32| (0..200).map(|x| HeightMm::new(x * y)).collect::<Vec<_>>();
    (0..90).for_each(|y| writer.write_row(&row(y)).unwrap());
    let mut reader = TerrainFileReader::open(writer.finish().unwrap(), 1 << 20).unwrap();
    let (x_um, y_um) = (199, 89);
    let last = reader.sample(TerrainPoint { x_um, y_um }).unwrap();
    assert_eq!(last, Some(HeightMm::new(199 * 89)));
}

/// A disk with room for the header and five heights.
struct Disk(Cursor<Vec<u8>>);

impl Write for Disk {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.0.position() == 88 + 5 * 4 {
            return Err(io::Error::other("disk full"));
        }
        self.0.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for Disk {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.0.seek(to)
    }
}

/// A file that was not finished can be neither opened nor written over.
#[test]
fn unfinished_files_are_refused() {
    let heights = heights();
    let rows: Vec<_> = heights.chunks(4).collect();
    let error = |rows: &[&[HeightMm]]| {
        let written = write(Cursor::new(Vec::new()), rows);
        written.err().unwrap().to_string()
    };
    assert_eq!(error(&rows[..2]), "incomplete terrain rows");
    assert_eq!(error(&[rows[0]; 4]), "too many terrain rows");
    let short = error(&[&rows[0][..3]]);
    assert_eq!(short, "terrain row width does not match header");
    let mut left = Cursor::new(Vec::new());
    drop(TerrainFileWriter::new(&mut left, ORIGIN, 7, 4, 3).unwrap());
    left.write_all(&bytes(HEIGHTS)).unwrap();
    let unfinished = open(left.get_ref()).err().unwrap().to_string();
    assert_eq!(unfinished, "invalid terrain header: not finalized");
    let taken = write(left, &rows).err().unwrap().to_string();
    assert_eq!(taken, "terrain destination is not empty");
    let disk = Disk(Cursor::new(Vec::new()));
    let mut writer = TerrainFileWriter::new(disk, ORIGIN, 7, 4, 3).unwrap();
    writer.write_row(rows[0]).unwrap();
    let full = writer.write_row(rows[1]).unwrap_err().to_string();
    assert_eq!(full, "terrain I/O failed: disk full");
    let poisoned = "terrain writer is poisoned by a previous write failure";
    assert_eq!(writer.write_row(rows[1]).unwrap_err().to_string(), poisoned);
    assert_eq!(writer.finish().err().unwrap().to_string(), poisoned);
}

/// A row that could not be read is read again when it is next asked for.
#[test]
fn a_short_read_can_be_retried() {
    let temp = Temp::new();
    let path = temp.join("fine.bin");
    std::fs::write(&path, file(LAYOUT)).unwrap();
    let mut reader = TerrainFileReader::open(std::fs::File::open(&path).unwrap(), BUDGET).unwrap();
    let mut sample = |y_um| reader.sample(TerrainPoint { x_um: -90, y_um });
    let (first, last) = (Some(HeightMm::new(-6)), Some(HeightMm::new(16)));
    assert_eq!(sample(24).unwrap(), first);
    let disk = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    disk.set_len(88 + 2 * 16 + 2).unwrap();
    assert!(matches!(sample(37), Err(TerrainFileError::Io(_))));
    std::fs::write(&path, file(LAYOUT)).unwrap();
    assert_eq!((sample(37).unwrap(), sample(24).unwrap()), (last, first));
}
