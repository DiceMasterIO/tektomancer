//! The `tektomancer` program: the files each command writes, and what it refuses.
#![allow(clippy::unwrap_used)]

#[path = "../../../tests/support/golden.rs"]
mod golden;
#[path = "../../../tests/support/temp.rs"]
mod temp;

use std::path::Path;
use std::process::{Command, Output};
use temp::Temp;

const ART: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/tactical/placeholder"
);

/// Runs `tektomancer <args>` in `dir`; `ART` stands for the placeholder library.
fn tektomancer(dir: &Path, args: &str) -> Output {
    let args = args.split(' ').map(|a| a.replace("ART", ART));
    let mut command = Command::new(env!("CARGO_BIN_EXE_tektomancer"));
    command.current_dir(dir).args(args).output().unwrap()
}

/// The `left | right` lines of a table.
fn rows(table: &str) -> impl Iterator<Item = (&str, &str)> {
    let lines = table.lines().map(str::trim).filter(|l| !l.is_empty());
    lines.map(|line| line.split_once(" | ").unwrap())
}

/// Runs a command that must succeed; what it printed.
fn done(dir: &Path, command: &str) -> String {
    let ran = tektomancer(dir, command);
    let said = String::from_utf8(ran.stderr).unwrap();
    assert!(ran.status.success(), "{command}: {said}");
    String::from_utf8(ran.stdout).unwrap()
}

#[test]
fn commands_write_their_files() {
    // One area of legacy terrain is the quickest world there is.
    let commands = "
        generate --seed 12 --size 64x64 --terrain legacy --out w | w/areas/00_00/cells.bin
        export --world w --out o --quality 513 | o/area_00_00.png
        export --world w --out o --area 0,0 --quality 1k --style atlas | o/area_00_00.png
        export --world w --out o --detail | o/area_00_00_detail.png
        export --world w --out o --detail --style atlas | o/area_00_00.png
        export --world w --out o --format json | o/area_00_00.json
        export --world w --out o --overview | o/overview.png
        export --world w --out o --overview --quality 512 --style atlas | o/overview.png
        tactical render --layout wall_junctions --library ART --ppsq 16 --grid --out t.png | t.png
        tactical render --layout marsh --library ART --ppsq 32 --no-grade --out t | t/marsh.png
        tactical import ART/effects --base ART --out lib | lib/catalog.json
        dungeon --size 24x20 --library ART --ppsq 32 --out d.json --render d.png | d.png
        dungeon --size 24x20 --library ART --out d.json --scene s.json | s.json
        dungeon --size 24x20 --out d.json --meta m.json | m.json
        dungeon --seed 5 --kind cave --size 24x20 --out c.json --rules r.json | r.json
    ";
    let dir = Temp::new();
    let cases = rows(commands).map(|(command, file)| {
        done(&dir, command);
        (command.to_owned(), std::fs::read(dir.join(file)).unwrap())
    });
    golden::check("commands", cases);
    let world = std::fs::read_to_string(dir.join("w/world.json")).unwrap();
    assert!(world.contains("\"mean_density_per_km2\": 15"), "{world}");
    let said = done(&dir, "tactical validate ART");
    assert!(said.contains(": ok (295 assets"), "{said}");
}

/// A preview is a world of its own and the image of it.
#[test]
fn preview_draws_a_new_world() {
    let dir = Temp::new();
    let command = "preview --seed 12 --size 64x64 --quality 512 --style atlas --out p";
    done(&dir, command);
    assert!(dir.join("p/world/world.json").is_file());
    let image = std::fs::read(dir.join("p/overview.png")).unwrap();
    golden::check("preview", [(command.to_owned(), image)]);
}

/// Every refusal says what is wrong, before any output.
#[test]
fn bad_requests_are_refused() {
    let refused = "
        generate --seed 42 --micro --terrain legacy --out art | not empty
        generate --seed 42 --micro --out n --fine-ram-bytes 1 | admitted
        generate --seed 1 --terrain legacy --out n --fine-ram-bytes 1 | require --terrain fine
        generate --seed 1 --terrain legacy --out n --recipe 5 | --recipe requires --terrain fine
        generate --seed 1 --out n --recipe 3 | 3 is not in 4..=9
        generate --seed 1 --out n --recipe 10 | 10 is not in 4..=9
        generate --seed 1 --out n --size 10x10 | size
        generate --seed 1 --out n --size 500 | size must look like 500x1000
        generate --seed 1 --out n --latitude 15 | latitude must look like 35,55
        generate --seed 1 --out n --latitude a,b | southern latitude must be a number
        export --world absent --out n | did not finish
        export --world art --out n --area 1 | area must look like 1,1
        export --world art --out n --style painted | invalid value 'painted'
        export --world art --out n --quality 511 | invalid value '511'
        export --world art --out n --quality 33k | invalid value '33k'
        export --world art --out n --format json --style atlas | --style is valid only for area or
        export --world art --out n --format json --quality 8k | --quality is valid only for area or
        export --world art --out n --format json --detail | --detail is valid only for area PNG
        export --world art --out n --detail --overview | cannot be used with '--overview'
        export --world art --out n --detail --quality 4k | cannot be used with '--quality
        export --world art --out n --style atlas-oblique | valid only for overview
        export --world art --out n --society political | valid only for overview
        export --world art --out n --block 0,0,0,0 | removed in 1.0; use `tektomancer-refine render
        preview --seed 42 --out n --px 16 --quality 8k | cannot be used with
        preview --seed 42 --out n --px 16 --style atlas | cannot be used with
        tactical render --layout atlantis --library ART --out n | neither a built-in layout
        tactical validate art | prop.barrel: [image_missing]
        dungeon --size 48 --out n | size `48` is not WxH
        dungeon --size 8x40 --out n | 8
    ";
    let dir = Temp::new();
    std::fs::create_dir(dir.join("art")).unwrap();
    std::fs::copy(format!("{ART}/catalog.json"), dir.join("art/catalog.json")).unwrap();
    for (command, reason) in rows(refused) {
        let ran = tektomancer(&dir, command);
        let said = String::from_utf8(ran.stderr).unwrap();
        assert!(
            !ran.status.success() && said.contains(reason),
            "{command}: {said}"
        );
        assert!(!dir.join("n").exists(), "{command} wrote output");
    }
}
