//! The plain layers of a world: cells, overview, shore, water, the
//! continent's rivers, and the manifest.

use crate::{bytes, damage, golden, refused, temp::Temp};
use std::fs;
use tektomancer_core::{biome::Frame, water::AreaWater, *};

/// Fields follow each other, little-endian. Byte k of the first row holds k,
/// bar the enums; the other rows hold noise.
#[test]
fn cells_keep_their_layout() {
    let mut file = vec![0; 512 * 512 * CELL_BYTES];
    blake3::Hasher::new().finalize_xof().fill(&mut file);
    (0..39).zip(&mut file).for_each(|(k, byte)| *byte = k);
    for row in file.as_chunks_mut::<CELL_BYTES>().0 {
        (row[4], row[5], row[36]) = (row[4] % 3, row[5] % 7, row[36] % 4);
    }
    let read = |file: &[u8]| decode_cells("cells.bin", file).map_err(|e| e.to_string());
    let cells = read(&file).unwrap();
    assert!(encode_cells(&cells) == file);
    let c = *cells.get(CellCoord::new(0, 0).unwrap());
    let kinds = (c.terrain, c.cover, c.road);
    assert_eq!(kinds, (TerrainKind::Land, Cover::Rock, RoadClass::None));
    let ground = (c.height.raw(), c.slope_milli_deg, c.aspect_deg);
    assert_eq!(ground, (0x0302_0100, 0x0706, 0x0908));
    let climate = (c.temperature.raw(), c.rainfall.raw(), c.moisture);
    assert_eq!(climate, (0x0b0a, 0x0d0c, 14));
    let flow = (c.drainage_area_cells, c.discharge.raw());
    assert_eq!(flow, (0x1312_1110, 0x1b1a_1918_1716_1514));
    let river = (c.watercourse_order, c.watercourse_width_dm);
    assert_eq!(river, (28, 0x201f_1e1d));
    assert_eq!((c.height_above_river_dm, c.wetness), (0x2221, 35));
    assert_eq!((c.forest_density, c.built_by), (15, 0x2625));
    let mut flat = AreaCells::flat(Cell::default());
    flat.set(CellCoord::new(7, 9).unwrap(), c);
    assert_eq!(encode_cells(&flat)[(9 * 512 + 7) * 39..][..39], file[..39]);
    for (at, field, value) in [(4, "terrain", 3), (5, "cover", 7), (36, "road", 4)] {
        let known = std::mem::replace(&mut file[at], value);
        let error = format!("cells.bin holds unknown {field} discriminant {value}");
        assert_eq!(read(&file).unwrap_err(), error);
        file[at] = known;
    }
    file.push(0);
    for length in [0, file.len() - 2, file.len()] {
        let error = format!("cells.bin ended after {length} bytes, expected 10223616");
        assert_eq!(read(&file[..length]).unwrap_err(), error);
    }
}

#[test]
fn the_overview_keeps_its_layout() {
    let layout = "ARDAOVR\0 2u32 1u32
        -7i32 -8i16 9u16 1u8 7u8 10u32 4294967296u64
        -1i32 -1i16 -1i16 3u8 255u8 -1i32 -1i64";
    let read = |file: &[u8]| decode_overview("overview.bin", file);
    let overview = read(&bytes(layout)).unwrap();
    assert_eq!((overview.width, overview.height), (2, 1));
    let [a, b] = [0, 1].map(|i| overview.cells[i]);
    let climate = (a.height.raw(), a.temperature.raw(), a.rainfall.raw());
    assert_eq!((climate, a.regime as u8), ((-7, -8, 9), 1));
    let flow = (a.downstream, a.catchment_km2, a.discharge.raw());
    assert_eq!(flow, (Some(7), 10, 1 << 32));
    assert_eq!((b.regime as u8, b.downstream), (3, None));
    let reads = damage(&bytes(layout), |file| {
        read(file).map(|o| encode_overview(&o))
    });
    golden::check("overview", [("damage".to_owned(), reads)]);
    let empty = read(&bytes("ARDAOVR\0 0u32 0u32")).unwrap();
    assert!(empty.cells.is_empty());
    // With the first size the header, added last, overflows the byte count.
    let errors = "overview.bin is not a tektomancer overview layer <- ARDAOVR > ARDAOBJ
        overview.bin holds unknown climate regime discriminant 4 <- 1u8 7u8 > 4u8 7u8
        overview.bin holds unknown downstream direction discriminant 8 <- 1u8 7u8 > 1u8 8u8
        overview.bin ended after 60 bytes, expected 18446744073709551615 <- 2u32 1u32 > 208189800u32 4027518961u32, 2u32 1u32 > -1i32 -1i32
        overview.bin declares 4294967295x0 cells, too large to represent <- 2u32 1u32 > -1i32 0u32
        overview.bin declares 0x4294967295 cells, too large to represent <- 2u32 1u32 > 0u32 -1i32";
    refused(layout, |text| read(&bytes(text)), errors);
}

/// Version 1 has no pans, saline flags or thalwegs, and version 2 no
/// thalwegs: a terminal lake of version 1 is saline.
#[test]
fn water_forms_keep_all_three_layouts() {
    let layout = "ARDAWTR\0 3u32 2u32 3u32 1u32 2u32 3u32 2u32
        0u8 146u32 85u32 147u32 1630u16 420u32 2u8 -1i32 -1i32 -1i32 -1i16 -1i32
        0u8 0u8 0u8 3u8 0u8 0u8 5u8 1u8 1u8
        3u16 511u16 2800u32 565u32
        100u16 7u16 450u16 120u16 511u16 0u16 1u16 2u16
        40u16 10u16 12u16 0u8 40u16 22u16 1u16 1u8 41u16 0u16 512u16 1u8
        5u16 9u16 -500i16 1i16 -2i32 0u16 10u16 500i16 -500i16 3i32";
    let read = |file: &[u8]| decode_water(file, "water.bin");
    let full = read(&bytes(layout)).unwrap();
    let (s, t) = (full.segments[0], full.thalwegs[1]);
    let bed = [s.bankfull_width_dm, s.bankfull_depth_cm, s.belt_width_dm];
    let flow = (s.sinuosity_permille, s.slope_ppm);
    assert_eq!((bed, flow), ([146, 85, 147], (1_630, 420)));
    let delta = (full.deltas[0].radius_m, full.deltas[0].catchment_km2);
    let doline = (full.dolines[0].radius_dm, full.dolines[0].depth_dm);
    assert_eq!((delta, doline), ((2_800, 565), (450, 120)));
    let thalweg = (t.cell.index(), t.dx_dm, t.dy_dm, t.bed_mm);
    assert_eq!(thalweg, (5_120, 500, -500, 3));
    let mut second = full.clone();
    second.thalwegs.clear();
    let mut first = second.clone();
    first.pans.clear();
    let mut cases = Vec::new();
    let layouts = [encode_water, encode_water_v2, encode_water_v3];
    for (encode, held) in layouts.into_iter().zip([first, second, full.clone()]) {
        let file = encode(&full);
        assert_eq!(read(&file).unwrap(), held);
        let empty = AreaWater::default();
        assert_eq!(read(&encode(&empty)).unwrap(), empty);
        let reads = damage(&file, |file| read(file).map(|w| encode(&w)));
        cases.push((format!("damage {}", file[8]), reads));
        cases.push((format!("version {}", file[8]), file));
    }
    assert_eq!(cases[5].1, bytes(layout));
    golden::check("water", cases);
    let errors = "water.bin is not a tektomancer water layer <- ARDAWTR > ARDAOBJ
        water.bin holds unknown water version discriminant 0 <- 3u32 2u32 > 0u32 2u32
        water.bin holds unknown water version discriminant 4 <- 3u32 2u32 > 4u32 2u32
        water.bin ended after 156 bytes, expected 51539607684 <- 1u32 2u32 > -1i32 2u32
        water.bin holds unknown channel pattern discriminant 3 <- 2u8 -1i32 > 3u8 -1i32
        water.bin holds unknown lake origin discriminant 6 <- 5u8 1u8 1u8 > 6u8 1u8 1u8
        water.bin holds unknown lake terminal flag discriminant 2 <- 5u8 1u8 1u8 > 5u8 2u8 1u8
        water.bin holds unknown lake saline flag discriminant 2 <- 5u8 1u8 1u8 > 5u8 1u8 2u8
        water.bin holds unknown water cell discriminant 512 <- 3u16 511u16 > 3u16 512u16, 41u16 0u16 > 512u16 0u16
        water.bin holds unknown pan run discriminant 0 <- 12u16 0u8 > 0u16 0u8
        water.bin holds unknown pan run discriminant 255 <- 41u16 0u16 > 41u16 1u16
        water.bin holds unknown pan kind discriminant 2 <- 12u16 0u8 > 12u16 2u8
        water.bin holds unknown pan run order discriminant 0 <- 22u16 1u16 > 10u16 1u16
        water.bin holds unknown thalweg offset discriminant 0 <- -500i16 > -501i16, 500i16 -500i16 > 500i16 501i16
        water.bin holds unknown thalweg order discriminant 0 <- 0u16 10u16 500i16 > 5u16 9u16 500i16";
    refused(layout, |text| read(&bytes(text)), errors);
}

/// Runs of one class per row. A checksum guards the layer, and what it signs
/// is checked as well.
#[test]
fn the_shore_layer_keeps_its_layout() {
    let layout = "ARDASHOR 1u16 0u16 100000000u32 7u32 2u32 4u32 1u32 1u32
        0u32 2u32 2u16 3u8 0u32 4u32 1u16 5u8 0u32 6u32 1u16 1u8 1u32 0u32 1u16 7u8
        -9i64 5i64 12u32 431i16 2u8 9i64 8i64 700u32 -120i16 1u8 4u8";
    let sign = |body: &[u8]| [body, blake3::hash(body).as_bytes()].concat();
    let read = |file: &[u8]| ShoreLayer::decode(file, "shore.bin");
    let body = bytes(layout);
    let layer = read(&sign(&body)).unwrap();
    let reads = damage(&sign(&body), |file| read(file).map(|layer| layer.encode()));
    assert!(!reads.contains(&1));
    // The grid of a changed header could fill the memory.
    let reads = damage(&body, |changed| {
        let sized = changed.len() < body.len() || changed[..36] == body[..36];
        let signed = sign(sized.then_some(changed).ok_or(())?);
        read(&signed).map(|_| changed.to_vec()).map_err(drop)
    });
    golden::check("shore", [("signed damage".to_owned(), reads)]);
    let grid = [layer.spacing_um, layer.width, layer.height];
    assert_eq!(grid, [100_000_000, 7, 2]);
    let places = [1, 2, 3, 4, 6].map(|x| (x, 0));
    let places = [&places[..], &[(0, 1), (7, 0), (0, 2)]].concat();
    let classes = places.iter().map(|&(x, y)| layer.class_at(x, y) as u8);
    assert!(classes.eq([0, 3, 3, 5, 1, 7, 0, 0]));
    let (i, f) = (layer.islands[0], layer.landforms[0]);
    assert_eq!((i.x_um, i.y_um, i.cells, i.top_m), (-9, 5, 12, 431));
    assert_eq!((f.x_um, f.y_um, f.area_km2, f.relief_m), (9, 8, 700, -120));
    assert_eq!([i.cause as u8, f.kind as u8, f.cause as u8], [2, 1, 4]);
    let errors = "shore.bin is not a tektomancer shore layer <- ARDASHOR > ARDATERR
        shore.bin holds unknown shore major version discriminant 2 <- 1u16 0u16 > 2u16 0u16
        shore.bin declares 4294967295x4294967295 cells, too large to represent <- 7u32 2u32 > -1i32 -1i32
        shore.bin: invalid shore layer: run outside the grid <- 0u32 2u32 2u16 > 2u32 2u32 2u16, 0u32 2u32 2u16 > 0u32 6u32 2u16, 0u32 2u32 2u16 > 0u32 -1i32 2u16
        shore.bin: invalid shore layer: overlapping runs <- 0u32 2u32 2u16 > 0u32 3u32 2u16
        shore.bin holds unknown shore class discriminant 8 <- 1u16 7u8 > 1u16 8u8
        shore.bin holds unknown island cause discriminant 4 <- 431i16 2u8 > 431i16 4u8
        shore.bin holds unknown landform kind discriminant 3 <- 1u8 4u8 > 3u8 4u8
        shore.bin holds unknown landform cause discriminant 7 <- 1u8 4u8 > 1u8 7u8";
    refused(layout, |text| read(&sign(&bytes(text))), errors);
    // A reader ignores the minor version; a run holds at most 65,535 cells.
    let newer = bytes(&layout.replacen("1u16 0u16", "1u16 1u16", 1));
    assert_eq!(read(&sign(&newer)).unwrap(), layer);
    let mut wide = layer;
    (wide.width, wide.height, wide.classes) = (70_000, 1, vec![ShoreClass::Cliff; 70_000]);
    assert_eq!(read(&wide.encode()).unwrap(), wide);
}

/// Unknown sections are skipped, and a record ends within its section: in
/// the last case its course lies in the next one.
#[test]
fn continent_rivers_keep_their_layout() {
    let layout = "ARDACOB\0 1u16 1u16 2u32 48u32
        2u16 1020u32 4100000u64 1u16 0u32
        1u16 9385u32 33249619483u64 0u16 2u32 10u16 3u16 11u16 65535u16";
    let read = |file: &[u8]| decode_continent_objects("continent.bin", file);
    let rivers = read(&bytes(layout)).unwrap().rivers;
    let river = &rivers[1];
    let flow = (river.id, river.catchment_km2, river.discharge.raw());
    assert_eq!(flow, (1, 9_385, 33_249_619_483));
    let course = [KmCoord::new(10, 3), KmCoord::new(11, u16::MAX)];
    assert_eq!(river.course, course);
    assert_eq!([rivers[0].feeds, river.feeds], [Some(1), None]);
    let rewrite = |file: &[u8]| read(file).map(|o| encode_continent_objects(&o));
    let reads = damage(&bytes(layout), rewrite);
    golden::check("continent", [("damage".to_owned(), reads)]);
    let newer = layout.replacen("1u16 1u16", "3u16 1u16", 1);
    let newer = newer + " 777u16 1u32 4u32 1u8 2u8 3u8 4u8 778u16 0u32 0u32";
    assert_eq!(read(&bytes(&newer)).unwrap().rivers, rivers);
    let errors = "continent.bin is not a tektomancer continent objects layer <- ARDACOB > ARDAOBJ
        continent.bin ended after 47 bytes, expected 48 <- 48u32 > 47u32
        continent.bin ended after 16 bytes, expected 20 <- 1u16 1u16 2u32 48u32 > 2u16 1u16 1u32 16u32";
    refused(layout, |text| read(&bytes(text)), errors);
}

const WORLD: &str = r#"{"format_version":4,"arda_version":"0.1.0","seed":18446744073709551615,
"config":{"size_km":{"width":102,"height":204},"latitude_band":{"south_deg":35,"north_deg":55},
"mean_density_per_km2":15},"areas_wide":2,"areas_high":4,"stats":{"land_fraction_permille":612,
"area_count":8,"settlement_count":5,"named_river_count":2,"river_count":3},
"fine_terrain":{"recipe_version":9,"attempt":3}}"#;

/// Manifests from before a field existed still read. Another format major,
/// broken text and a missing file, the sign of an unfinished batch, do not.
#[test]
fn the_manifest_keeps_its_fields() {
    let dir = Temp::new();
    let path = dir.join(MANIFEST_NAME);
    let missing = read_manifest(&dir).unwrap_err().to_string();
    assert!(missing.contains("the batch did not finish"));
    let text = WORLD.replace('\n', "");
    let edited = |from: &str, to: &str| {
        fs::write(&path, text.replace(from, to)).unwrap();
        read_manifest(&dir).map_err(|e| e.to_string())
    };
    let world = edited("", "").unwrap();
    assert_eq!(serde_json::to_string(&world).unwrap(), text);
    write_manifest(&dir, &world).unwrap();
    let written = fs::read(&path).unwrap();
    golden::check("manifest", [("world.json".to_owned(), written)]);
    let uncounted = edited(r#","river_count":3"#, "").unwrap();
    assert_eq!(uncounted.stats.river_count, 0);
    let fine = r#","fine_terrain":{"recipe_version":9,"attempt":3}"#;
    let (legacy, plain) = (edited(fine, "").unwrap(), text.replace(fine, ""));
    assert_eq!(serde_json::to_string(&legacy).unwrap(), plain);
    for major in [3, 5] {
        let refused = edited("version\":4", &format!("version\":{major}")).unwrap_err();
        let rule = "is not supported by this build (4); regenerate from the seed";
        assert_eq!(refused, format!("world format {major} {rule}"));
    }
    let broken = edited("{", "{ not json").unwrap_err();
    assert!(broken.contains("is unreadable"));
    assert!(write_manifest(&dir.join("absent"), &world).is_err());
    // Seasons move the climate lines from recipe 9 on.
    let frame = Frame::new(35, 55, 2_040);
    let eighth = edited("version\":9", "version\":8").unwrap();
    let frames = [&world, &eighth, &legacy].map(Manifest::biome_frame);
    assert_eq!(frames, [frame.with_seasons(true), frame, frame]);
}

/// Version 0.2.0 wrote recipe 5 for terrain that recipe 6 formed, and only
/// recipe 6 writes a shore layer.
#[test]
fn recipe_5_with_shores_is_recipe_6() {
    let dir = Temp::new();
    let read = |recipe: u16| {
        let world = WORLD.replace("version\":9", &format!("version\":{recipe}"));
        fs::write(dir.join(MANIFEST_NAME), world).unwrap();
        let world = read_manifest(&dir).unwrap();
        world.fine_terrain.unwrap().recipe_version
    };
    assert_eq!([4, 5, 6].map(read), [4, 5, 6]);
    fs::create_dir(dir.join("terrain")).unwrap();
    fs::write(dir.join(SHORE_PATH), "shore").unwrap();
    assert_eq!([4, 5, 6].map(read), [4, 6, 6]);
}
