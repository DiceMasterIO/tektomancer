//! PNG exports with the society layer (logic/04 §overlay).

use crate::{golden, settled, society, temp::Temp};
use std::path::PathBuf;
use tektomancer::{ExportError, ImageQuality, MapStyle, OverviewLook, World};
use tektomancer_midzoom::export::{export_area, export_overview, SocietyMode};
use tektomancer_midzoom::land::export::AreaLandOverlay;
use SocietyMode::{Auto, Off, On, Political};

fn read(written: Result<PathBuf, ExportError>) -> Vec<u8> {
    std::fs::read(written.unwrap()).unwrap()
}

/// `Off` is the plain export, `Auto` the society layer where there is one.
#[test]
fn exports() {
    let world = World::load(society::settled()).unwrap();
    let (size, atlas) = (ImageQuality::new(513).unwrap(), MapStyle::Atlas);
    let area = |mode| {
        let out = Temp::new();
        read(export_area(&world, (0, 3), &out, size, atlas, mode))
    };
    let overview = |mode| {
        let out = Temp::new();
        let look = (MapStyle::Classic, OverviewLook::default());
        read(export_overview(&world, &out, size, look, mode))
    };
    let (on, out) = (area(On), Temp::new());
    let bare = tektomancer::export_area_with_quality_and_style(&world, 0, 3, &out, size, atlas);
    assert!(area(Off) == read(bare) && area(Auto) == on);
    let cases = [
        ("area", on),
        ("overview", overview(On)),
        ("political", overview(Political)),
    ];
    golden::check("exports", cases.map(|(name, png)| (name.to_owned(), png)));
}

#[test]
fn impossible_society_layers_are_refused() {
    let out = Temp::new();
    let [bare, settled] = [society::world::plain(), society::settled()].map(World::load);
    let (bare, settled) = (bare.unwrap(), settled.unwrap());
    let size = ImageQuality::new(513).unwrap();
    let overview = |world, oblique, mode| {
        let look = (MapStyle::Atlas, OverviewLook { oblique });
        export_overview(world, &out, size, look, mode)
    };
    let area = |world, mode| export_area(world, (0, 0), &out, size, MapStyle::Atlas, mode);
    for (refused, why) in [
        (overview(&bare, false, On), "tektomancer settle"),
        (overview(&bare, false, Political), "tektomancer settle"),
        (area(&bare, On), "tektomancer settle"),
        (overview(&settled, true, On), "oblique"),
        (area(&settled, Political), "overview exports only"),
    ] {
        let refused = refused.unwrap_err().to_string();
        assert!(refused.contains(why), "{refused}");
    }
    // Without society `Auto` is the plain export.
    area(&bare, Auto).unwrap();
}

/// A settlement on an area border is the same pixels from either side, and
/// rows of another width are refused.
#[test]
fn areas_join() {
    let side = 4_096;
    let [west, east] = [0, 1].map(|x| AreaLandOverlay::new(settled().land.clone(), (x, 1), side));
    // Hamlet or village nearest the border between areas 0,1 and 1,1.
    let towns = &settled().land.people().files.settlements.settlements;
    let row = towns.iter().filter(|s| (51_200..102_400).contains(&s.y_m));
    let town = row.min_by_key(|s| (s.x_m - 51_200).abs()).unwrap();
    let y = town.y_m * 2 / 25 - 60;
    let paint = |overlay: &AreaLandOverlay, x: i64, w: usize| {
        let mut rgb = vec![118; w * 120 * 3];
        overlay.paint_window((x, y), (w, 120), &mut rgb).unwrap();
        rgb
    };
    let whole = paint(&west, 4_096 - 80, 160);
    let halves = [paint(&west, 4_096 - 80, 80), paint(&east, 4_096, 80)];
    for (k, row) in whole.chunks(480).enumerate() {
        let line = k * 240..(k + 1) * 240;
        let [left, right] = halves.each_ref().map(|half| &half[line.clone()]);
        assert!(row[..240] == *left && row[240..] == *right, "row {k}");
    }
    assert!(whole.iter().filter(|&&v| v != 118).count() > 500);
}
