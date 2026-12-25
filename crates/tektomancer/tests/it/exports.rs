use crate::{area_dir, golden, saved, temp::Temp};
use std::path::PathBuf;
use tektomancer::{export_area, export_area_with_quality_and_style, export_area_with_scale};
use tektomancer::{
    export_overview, export_overview_with_look, export_overview_with_quality_and_style,
};
use tektomancer::{
    AreaImageScale, ExportError, ExportFormat, ImageQuality, MapStyle, OverviewLook, World,
};

/// Area 1,1 reads all eight neighbours; area 0,0 meets two world edges.
#[test]
fn exports_are_pinned() {
    let dir = saved(3, 3);
    let world = World::load(&dir).unwrap();
    let out = Temp::new();
    let size = ImageQuality::new(513).unwrap();
    let mut cases = Vec::new();
    let mut keep = |case: String, written: Result<PathBuf, ExportError>| {
        let path = written.unwrap();
        let name = path.file_name().unwrap().to_str().unwrap();
        cases.push((format!("{case} {name}"), std::fs::read(&path).unwrap()));
    };
    for style in [MapStyle::Classic, MapStyle::Atlas] {
        let area = |x| export_area_with_quality_and_style(&world, x, x, &out, size, style);
        keep(format!("{style:?}"), area(0));
        keep(format!("{style:?}"), area(1));
        let overview = export_overview_with_quality_and_style(&world, &out, size, style);
        keep(format!("{style:?}"), overview);
    }
    let detail = AreaImageScale::Detail;
    let detail = export_area_with_scale(&world, 0, 0, &out, ExportFormat::Png, detail);
    keep("detail".into(), detail);
    keep("small".into(), export_overview(&world, &out, 48));
    keep(
        "json".into(),
        export_area(&world, 0, 0, &out, ExportFormat::Json),
    );
    golden::check("exports", cases);
}

/// A failed export names the layer it could not read, keeps the image of an
/// earlier run and leaves no partial file.
#[test]
fn a_failed_export_changes_nothing() {
    let dir = saved(3, 3);
    let world = World::load(&dir).unwrap();
    let out = Temp::new();
    let size = ImageQuality::new(512).unwrap();
    for name in ["area_01_01.png", "overview.png"] {
        std::fs::write(out.join(name), "earlier image").unwrap();
    }
    for (x, y) in (0..3).flat_map(|y| (0..3).map(move |x| (x, y))) {
        let (area, hidden) = (area_dir(&dir, x, y), dir.join("hidden"));
        std::fs::rename(&area, &hidden).unwrap();
        let atlas = MapStyle::Atlas;
        for failed in [
            export_area_with_quality_and_style(&world, 1, 1, &out, size, atlas),
            export_overview_with_quality_and_style(&world, &out, size, atlas),
            export_overview_with_quality_and_style(&world, &out, size, MapStyle::Classic),
        ] {
            let path = area.join("cells.bin").display().to_string();
            assert!(failed.unwrap_err().to_string().contains(&path));
        }
        std::fs::rename(&hidden, &area).unwrap();
    }
    std::fs::write(area_dir(&dir, 2, 0).join("cells.bin"), "damaged").unwrap();
    let atlas = MapStyle::Atlas;
    export_area_with_quality_and_style(&world, 1, 1, &out, size, atlas).unwrap_err();
    let left = std::fs::read_dir(&*out).unwrap();
    let left = left.map(|entry| std::fs::read(entry.unwrap().path()).unwrap());
    assert_eq!(left.collect::<Vec<_>>(), [b"earlier image"; 2]);
}

#[test]
fn options_that_do_not_fit_are_refused() {
    let dir = saved(1, 1);
    let world = World::load(&dir).unwrap();
    let out = Temp::new();
    let detail = AreaImageScale::Detail;
    let json = export_area_with_scale(&world, 0, 0, &out, ExportFormat::Json, detail);
    assert!(matches!(json, Err(ExportError::InvalidImageScale)));
    // The oblique look needs the relief of a recipe-5 world.
    let look = OverviewLook { oblique: true };
    let size = ImageQuality::DEFAULT;
    for style in [MapStyle::Classic, MapStyle::Atlas] {
        export_overview_with_look(&world, &out, size, style, look).unwrap_err();
    }
    assert_eq!(std::fs::read_dir(&*out).unwrap().count(), 0);
}
