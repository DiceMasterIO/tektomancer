//! Grids, ids, climate, light and water laws: hand-worked numbers.

use crate::{golden, refused};
use rand_core::RngCore;
use std::collections::BTreeSet;
use std::fmt::Debug;
use tektomancer_core::biome::{aspect::*, climate::*, ground::*, latitude::*, *};
use tektomancer_core::hydrology::{channel_width_dm, JunctionId, ReachId};
use tektomancer_core::{fixed::round_ratio, water::*, *};

/// A number of a table row as the type a rule takes.
fn n<T: TryFrom<i128, Error: Debug>>(value: i128) -> T {
    value.try_into().unwrap()
}

fn some(value: impl Into<i128>) -> Option<i128> {
    Some(value.into())
}

fn numbers<T: std::str::FromStr<Err: Debug>>(text: &str) -> Vec<T> {
    text.split(' ').map(|n| n.parse().unwrap()).collect()
}

/// Checks lines `rule: inputs = output, inputs = output`; `none` is no output.
fn table(rows: &str, rule: impl Fn(&str, &[i128]) -> Option<i128>) {
    for line in rows.trim().lines() {
        let (name, cases) = line.trim().split_once(": ").unwrap();
        for case in cases.split(", ") {
            let (inputs, output) = case.split_once(" = ").unwrap();
            let found = rule(name, &numbers(inputs));
            assert_eq!(found, output.parse().ok(), "{name}: {case}");
        }
    }
}

/// Every draw of every world comes from these streams, one per key.
#[test]
fn random_streams_are_frozen_and_distinct() {
    use Stage::{Blocks, Bundles, Erosion, Plates, Relief, Tectonics, Upsample, Water};
    let mut seen = BTreeSet::new();
    let cases = [Tier::Continent, Tier::Area, Tier::Block].map(|tier| {
        let mut bytes = Vec::new();
        let first = [Plates, Tectonics, Upsample, Relief];
        for stage in first.into_iter().chain([Water, Blocks, Bundles, Erosion]) {
            for vary in 0..5 {
                let [x, y] = [3 + i32::from(vary == 1), 11 - 22 * i32::from(vary == 2)];
                let key = SeedKey::new(tier, stage, x, y, u8::from(vary == 3));
                let mut draw = [0; 16];
                rng(42 + u64::from(vary == 4), key).fill_bytes(&mut draw);
                assert!(seen.insert(draw));
                bytes.extend(draw);
            }
        }
        (format!("{tier:?}"), bytes)
    });
    golden::check("streams", cases);
}

/// Demand for water is 300 mm a year and 35 mm more per degree above
/// freezing. Snow lies from -4 C to full cover at -7 C, and steep faces shed
/// three quarters. Bare rock is half exposed at 35 degrees on open ground, at
/// 45 under a closed canopy and at 27 above the tree line. Poleward of 45
/// degrees the lines move 0.4 C colder per degree, at most 10.
#[test]
fn climate_gives_the_worked_numbers() {
    let rows = "
        ramp: 0 100 -5 = 0, 0 100 50 = 2048, 0 100 100 = 4096, 100 0 25 = 3456
        ramp: 5 5 4 = 0, 5 5 5 = 4096
        demand: -500 = 300, 0 = 300, 1000 = 650
        moisture: 650 1000 = 256, 0 900 = 0, 3000 0 = 768
        canopy: 0 = 0, 77 = 0, 128 = 1167, 256 = 4096, 768 = 4096
        snow: -400 0 = 0, -550 0 = 2048, -700 0 = 4096, -900 4096 = 2560, -900 6000 = 1024
        trees: -100 = 0, 150 = 2048, 400 = 4096
        old trees: 100 = 0, 250 = 2048
        rock: 35000 0 4096 = 2048, 45000 4096 4096 = 2048, 27000 0 0 = 2048, 35000 4096 4096 = 0
        shift: 30000 = 0, 45000 = 0, 45025 = -1, 55000 = -400, -65000 = -800
        shift: 70000 = -1000, -2147483648 = -1000
        sun: 45000 = 4096, 5000 = 2048, 0 = 0, -45000 = -4096
        latitude: 101 0 = -30000, 101 25 = -35000, 101 100 = -50000, 101 -9 = -30000
        latitude: 101 900 = -50000, 0 1 = -50000
        aspect: 0 = 360, 90 = 90, 360 = 360, 450 = 90
        northness: 0 = 0, 180 = -4096, 360 = 4096
        bearing: 0 = none, 360 = 0, 90 = 90";
    table(rows, |rule, v| match rule {
        "ramp" => some(smooth_q12(n(v[0]), n(v[1]), n(v[2]))),
        "demand" => some(pet_mm(n(v[0]))),
        "moisture" => some(moisture_index_q8(n(v[0]), n(v[1]))),
        "canopy" => some(water_limit_q12(n(v[0]))),
        "snow" => some(Lines::MID.snow_q12(n(v[0]), n(v[1]))),
        "trees" => some(Lines::MID.growth_q12(n(v[0]))),
        "old trees" => some(Lines::LEGACY.growth_q12(n(v[0]))),
        "rock" => some(rock_q12(n(v[0]), n(v[1]), n(v[2]))),
        "shift" => some(cold_shift_centi(n(v[0]))),
        "sun" => some(hemisphere_q12(n(v[0]))),
        "latitude" => some(Frame::new(-50, -30, n(v[0])).latitude_mdeg(n(v[1]))),
        "aspect" => some(encode(n(v[0]))),
        "northness" => some(northness_q12(n(v[0]))),
        _ => bearing(n(v[0])).map(Into::into),
    });
    let frame = Frame::new(35, 65, 2_040);
    assert_eq!((frame.seasonal(), frame.lines(65_000)), (false, Lines::MID));
    let (frame, north) = (frame.with_seasons(true), Lines::at(65_000));
    assert_eq!((frame.seasonal(), frame.lines(65_000)), (true, north));
    assert_eq!((north.snow, north.tree), ((-1_200, -1_500), (-900, -400)));
}

/// The refiner's `f64` rules agree with the world's integer rules.
#[test]
fn both_forms_of_a_rule_agree() {
    for x in (-1_600..=1_600).step_by(20) {
        let (t, wide) = (f64::from(x) / 100.0, i64::from(x));
        let mut pairs = vec![
            (smoothstep(-9.0, 9.0, t), smooth_q12(-900, 900, wide)),
            (hemisphere(t), hemisphere_q12(x * 10)),
            (sunward(0.5, t), sunward_q12(60, x * 10)),
            (water_limit(t / 2.56), water_limit_q12(x)),
        ];
        for lines in [Lines::LEGACY, Lines::at(65_000)] {
            let growth = lines.growth_q12(wide);
            pairs.extend([(lines.growth(t), growth), (1.0 - lines.alpine(t), growth)]);
            pairs.push((lines.snow(t, 0.0), lines.snow_q12(wide, 0)));
            pairs.push((lines.snow(t, 45.0), lines.snow_q12(wide, ONE)));
        }
        for (canopy, growth) in [(0, 4), (4, 4), (2, 1)] {
            let float = rock(t * 4.0, f64::from(canopy) / 4.0, f64::from(growth) / 4.0);
            let [canopy, growth] = [canopy, growth].map(|v| i64::from(v) * ONE / 4);
            pairs.push((float, rock_q12(wide * 40, canopy, growth)));
        }
        for (rule, (float, fixed)) in pairs.into_iter().enumerate() {
            let apart = (float - fixed as f64 / ONE as f64).abs();
            assert!(apart < 2e-3, "rule {rule} at {x}: {float} {fixed}");
        }
    }
    let exact = |found: f64, value: f64| assert!((found - value).abs() < 1e-8, "{found} {value}");
    exact(Frame::new(-50, -30, 101).latitude_deg(12.5), -32.5);
    exact(water_balance(1_300.0, 10.0), 2.0);
    exact(smoothstep(5.0, 5.0, 4.9), 0.0);
    exact(smoothstep(5.0, 5.0, 5.0), 1.0);
    exact(tan_deg(-9.0), 0.0);
    exact(tan_deg(60.0), 3_f64.sqrt());
    exact(tan_deg(90.0), 5.671_281_819_6); // of 80 degrees
}

/// Compass bearings are right to the degree. A slope is sunny within 60
/// degrees of the sun's side: south in the north, north in the south, nowhere
/// on the equator or on flat ground.
#[test]
fn slopes_face_the_compass_and_the_sun() {
    for deg in 0..360_u16 {
        let (sin, cos) = f64::from(deg).to_radians().sin_cos();
        #[allow(clippy::cast_possible_truncation)]
        let [east, south] = [sin, -cos].map(|v| (v * 1e6).round() as i64);
        assert_eq!(compass_bearing(east, south), Some(deg));
        for turn in [-360, 0, 360] {
            let ours = cos_q12(i64::from(deg) + turn) as f64;
            assert!((ours - cos * ONE as f64).abs() <= 0.51, "{deg}");
        }
        let faces = [(120..=240).contains(&deg), !(61..300).contains(&deg)];
        let sides = [45_000, -45_000].map(|latitude| sunny(encode(deg), latitude));
        assert_eq!(sides, faces, "{deg}");
    }
    assert_eq!(compass_bearing(0, 0), None);
    assert!(!sunny(FLAT, 45_000) && !sunny(180, 0));
}

/// Width is 4 m and depth 0.3 m at 1 m3/s, by the powers 0.5 and 0.4 of the
/// discharge; braiding starts at 12,500 ppm x (4 Q)^-0.44. Ratios round
/// halves away from zero. Reach ids count the steps NW, N, NE, W, E, SW, S,
/// SE from a cell, and bit 63 marks a point.
#[test]
fn water_and_grids_give_the_worked_numbers() {
    let rows = "
        width: 0 = 0, 40 = 8, 999 = 39, 1000 = 40, 25000 = 200, 33249619483 = 230649
        width: 18446744073709551615 = none
        depth: 0 = 0, 1 = 1, 40 = 8, 1000 = 30, 100000 = 189, 10000000 = 1194
        depth: 18446744073709551615 = none
        braiding: 1000 = 6792, 10000 = 2466
        log2: 0 = 0, 1 = 0, 3 = 103872, 1024 = 655360, 4611686018427387904 = 4063232
        exp2: 0 = 65536, 196608 = 524288, -65536 = 32768, 32768 = 92681
        exp2: 3932160 = 18446744073709551615, -13107200 = 0
        ratio: 7 2 = 4, -7 2 = -4, 7 -2 = -4, -7 -2 = 4, 4 3 = 1, 5 3 = 2, -4 3 = -1
        cell: 3 2 = 1027, 511 511 = 262143, 512 0 = none, 0 512 = none
        step: 1 1 0 0 = 34359738376, 1 1 1 0 = 34359738377, 1 1 2 0 = 34359738378
        step: 1 1 0 1 = 34359738379, 1 1 1 1 = none, 1 1 2 1 = 34359738380
        step: 1 1 0 2 = 34359738381, 1 1 1 2 = 34359738382, 1 1 2 2 = 34359738383
        step: 1 1 3 1 = none, 1 1 1 3 = none, 1 268435455 0 268435455 = 9223372002495037451
        step: 0 268435456 1 268435456 = none, 0 536870912 1 536870912 = none
        point: 10 2147483647 = 18446744069414584330, 0 2147483648 = none";
    let cell = |x, y| GlobalCell { x: n(x), y: n(y) };
    table(rows, |rule, v| match rule {
        "width" => channel_width_dm(DischargeMilli::new(n(v[0]))).map(Into::into),
        "depth" => bankfull_depth_cm(DischargeMilli::new(n(v[0]))).map(Into::into),
        "braiding" => some(braiding_slope_ppm(DischargeMilli::new(n(v[0])))),
        "log2" => some(log2_q16(n(v[0]))),
        "exp2" => some(exp2_q16(n(v[0]))),
        "ratio" => some(round_ratio(v[0], v[1])),
        "cell" => CellCoord::new(n(v[0]), n(v[1])).map(|at| at.index() as i128),
        _ => {
            let from = cell(v[0], v[1]);
            let point = rule == "point";
            let id = if point {
                ReachId::point(from)
            } else {
                ReachId::from_step(from, cell(v[2], v[3]))
            }?;
            assert_eq!((id.start(), id.is_point()), (from, point));
            some(id.0)
        }
    });
    let corner = cell(u32::MAX.into(), u32::MAX.into());
    assert_eq!(JunctionId::at(corner).cell(), corner);
    // The fine lattice starts at the centre of cell 0,0.
    let place = |x_um, y_um| TerrainPoint { x_um, y_um };
    assert_eq!(place(50_000_001, 0).fine_of_world(), place(1, -50_000_000));
}

/// Sides of 64 to 4,000 km, latitudes within 80 degrees, 1 to 200 people; by
/// default 500 by 1,000 km from 35 to 55 degrees north with 15 people.
#[test]
fn configurations_outside_the_range_are_refused() {
    let areas = |text: &str| {
        let v = numbers::<i16>(text);
        let [width, height, density] = [v[0], v[1], v[4]].map(i16::unsigned_abs);
        let size = SizeKm::new(width.into(), height.into());
        let config = GenerateConfig::new(size, LatitudeBand::new(v[2], v[3]), density)?;
        let names = config.area_coords().map(AreaCoord::dir_name);
        Ok::<Vec<_>, ConfigError>(names.collect())
    };
    let errors = "size 63x4000 km is out of range (each axis must be 64-4000 km) <- 64 4000 > 63 4000
        size 4000x63 km is out of range (each axis must be 64-4000 km) <- 64 4000 > 4000 63
        size 4001x64 km is out of range (each axis must be 64-4000 km) <- 64 4000 > 4001 64
        size 64x4001 km is out of range (each axis must be 64-4000 km) <- 64 4000 > 64 4001
        latitude band 80..80 is out of range (south < north, both within -80..80) <- -80 80 > 80 80
        latitude band -81..80 is out of range (south < north, both within -80..80) <- -80 80 > -81 80
        latitude band -80..81 is out of range (south < north, both within -80..80) <- -80 80 > -80 81
        density 0 people/km2 is out of range (must be 1-200) <- 80 200 > 80 0
        density 201 people/km2 is out of range (must be 1-200) <- 80 200 > 80 201";
    refused("64 4000 -80 80 200", areas, errors);
    assert_eq!(areas("64 4000 -80 80 200").unwrap()[77], "00_77");
    assert_eq!(areas("4000 64 0 1 1").unwrap()[77], "77_00");
    let row_major = ["00_00", "01_00", "00_01", "01_01"];
    assert_eq!(areas("102 102 0 1 1").unwrap(), row_major);
    let (size, band) = (SizeKm::new(500, 1_000), LatitudeBand::new(35, 55));
    let default = GenerateConfig::new(size, band, 15).unwrap();
    assert_eq!(GenerateConfig::default(), default);
}

/// A 2 km window (20 steps) centred on each segment, carried over its
/// largest feeder upstream and its outflow downstream.
#[test]
fn courses_are_measured_over_two_kilometres() {
    let segment = |id, feeds, discharge, course: Vec<(u16, u16)>| RiverSegment {
        global_id: ReachId(0),
        id,
        order: 1,
        width_dm: 8,
        discharge: DischargeMilli::new(discharge),
        feeds,
        ends: Terminus::Sea,
        course: course
            .iter()
            .map(|&(x, y)| CellCoord::new(x, y).unwrap())
            .collect(),
    };
    let rivers = [
        segment(1, Some(3), 90, (0..12).map(|i| (i, 50)).collect()),
        segment(2, Some(3), 80, (0..12).map(|i| (i, 70 - i)).collect()),
        segment(3, Some(4), 170, (11..14).map(|x| (x, 50)).collect()),
        segment(4, None, 170, (50..62).map(|y| (13, y)).collect()),
        segment(5, None, 40, (0..41).map(|i| (i, 20 + i / 2)).collect()),
        segment(6, None, 40, (0..5).map(|i| (i, 9)).collect()),
        segment(7, None, 40, vec![(5, 5)]),
    ];
    let windows = course_windows(&rivers).into_iter().map(|w| {
        let [x, y, to_x, to_y] = [w.first.x(), w.first.y(), w.last.x(), w.last.y()];
        let (bends, run) = (w.sinuosity_permille, w.run_permille);
        format!("{bends} {run} {x},{y} {to_x},{to_y}")
    });
    let expected = "1354 20000 0,50 13,57; 1285 24554 0,70 13,56; 1414 20000 3,50 13,60; \
        1407 20000 4,50 13,61; 1079 24140 10,25 30,35; 1000 4000 0,9 4,9; 1000 0 5,5 5,5";
    assert_eq!(windows.collect::<Vec<_>>().join("; "), expected);
}

/// A field of two rows from `x y spacing width: heights`.
fn field(text: &str) -> Result<TerrainField, TerrainFieldError> {
    let (shape, heights) = text.split_once(": ").unwrap();
    let v = numbers::<i64>(shape);
    let (x_um, y_um) = (v[0], v[1]);
    let heights = numbers(heights).into_iter().map(HeightMm::new).collect();
    let [spacing, width] = [v[2], v[3]].map(|v| u32::try_from(v).unwrap());
    TerrainField::new(TerrainPoint { x_um, y_um }, spacing, width, 2, heights)
}

/// Bilinear, rounded once with halves away from zero, within closed bounds.
#[test]
fn heights_are_interpolated_within_the_field() {
    let rows = "
        -7 19 1 3: 1 -2 3 4 5 -6; -7 19 = 1, -6 19 = -2, -5 19 = 3, -7 20 = 4, -5 20 = -6, -4 20 = none, -7 21 = none
        -100 -200 100 2: -1000 -800 -700 -500; -75 -125 = -725, 0 -100 = -500, -60 -200 = -920
        0 0 2 2: 0 1 -1 0; 1 0 = 1, 1 2 = -1, 1 1 = 0, -1 0 = none, 0 -1 = none
        -9223372036854775808 -10 10 2: 1 2 3 4; -9223372036854775798 0 = 4, 9223372036854775807 0 = none
        0 0 4294967295 2: -2147483648 2147483647 2147483647 -2147483648; 4294967295 0 = 2147483647, 2147483647 2147483647 = -1";
    for row in rows.trim().lines() {
        let (shape, samples) = row.trim().split_once("; ").unwrap();
        let field = field(shape).unwrap();
        table(&format!("height: {samples}"), |_, v| {
            let (x_um, y_um) = (n(v[0]), n(v[1]));
            let height = field.sample(TerrainPoint { x_um, y_um });
            height.map(|h| h.raw().into())
        });
    }
    let errors = "terrain grid axes must each contain at least two samples <- 0 0 1 2 > 0 0 1 1
        terrain grid spacing must be positive <- 0 0 1 2 > 0 0 0 2
        terrain grid height count does not match dimensions <- 0 0 1 2 > 0 0 1 3
        terrain grid extent overflows absolute coordinates <- 0 0 > 9223372036854775807 0, 0 0 > 0 9223372036854775807";
    refused("0 0 1 2: 0 0 0 0", field, errors);
    field("9223372036854775806 9223372036854775806 1 2: 0 0 0 0").unwrap();
}
