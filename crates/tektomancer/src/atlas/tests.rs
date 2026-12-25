use super::*;
use std::io::Cursor;
use tektomancer_core::{HeightMm, TerrainFileWriter};

/// Neighbouring areas read the same heights where they meet, and the file's
/// last nodes at the world's edge.
#[test]
fn neighbouring_windows_agree_with_the_file() {
    let (width, height, spacing) = (2622, 1313, 39_062_500);
    let file = Cursor::new(Vec::new());
    let origin = TerrainPoint { x_um: 0, y_um: 0 };
    let mut writer = TerrainFileWriter::new(file, origin, spacing, width, height).unwrap();
    for y in 0..1313 {
        let row: Vec<_> = (0..2622)
            .map(|x| HeightMm::new(1000 + 100 * x + 200 * y))
            .collect();
        writer.write_row(&row).unwrap();
    }
    let mut file = TerrainFileReader::open(writer.finish().unwrap(), 1 << 20).unwrap();
    let (west, east) = (AreaCoord::new(0, 0), AreaCoord::new(1, 0));
    let (bounds, left) = fine_window(&mut file, west, 150_000_000).unwrap();
    let (_, right) = fine_window(&mut file, east, 150_000_000).unwrap();
    let (left_sky, right_sky) = (
        sky_context(&mut file, west).unwrap(),
        sky_context(&mut file, east).unwrap(),
    );
    let at = |x_um| TerrainPoint {
        x_um,
        y_um: 25_000_000_000,
    };
    let seam = at(51_200_000_000);
    assert_eq!(left.sample(seam), Some(HeightMm::new(260_072)));
    assert_eq!(right.sample(seam), left.sample(seam));
    for x_um in [51_000_000_000, 51_200_000_000, 52_000_000_000] {
        assert_eq!(left_sky.sample(at(x_um)), right_sky.sample(at(x_um)));
    }
    for last in [at(102_300_000_000), at(bounds.max.x_um)] {
        assert_eq!(right.sample(last), file.sample(last).unwrap());
    }
}
