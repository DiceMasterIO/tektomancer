---
generated_at_commit: b6cae7350f6b
generated_date: 2026-10-13
capstone_version: 7.0.1
content_hash: 90ef2e787c56
paths_covered:
  - ":(top)Cargo.toml"
  - ":(top).gitattributes"
  - ":(top)deny.toml"
  - ":(top).github/**"
  - ":(top)tests/**"
  - ":(top)crates/*/src/**"
  - ":(top)crates/*/tests/**"
  - ":(top)crates/*/benches/**"
  - ":(top)apps/viewer/package.json"
  - ":(top)apps/viewer/vite.config.ts"
  - ":(top)apps/viewer/src/**"
  - ":(top)tools/art-gen/test/**"
  - ":(top)contract-kit/**"
  - ":(top)tools/release-gates.sh"
  - ":(top)tools/release.sh"
  - ":(top)apps/viewer/scripts/**"
  - ":(top)bindings/schema-baseline/**"
---



# Testing

772 Rust tests in 29,641 lines, for 183,000 lines of production code; 18 of them are release gates that only run on request.

## Running the tests

| What | Command |
|---|---|
| What a change can break, while working | `tools/test.sh` for uncommitted changes, `tools/test.sh main` for a whole branch |
| Everything, once before a merge or a release | `tools/test.sh --all`, the same as CI: `cargo test --workspace --all-features --no-fail-fast` |
| One crate | `cargo test -p tektomancer-town`; one subject of it: `cargo test -p tektomancer-town --test it interiors::` |
| Viewer | `npm test` in `apps/viewer` (Vitest, then `node --test scripts/`) |
| Art tooling | `node --test tools/art-gen/test/` |
| Contract kit checker | `node --test contract-kit/test/` |
| Release gates | `tools/release-gates.sh` on an idle machine (see [Release gates](#release-gates)) |

`tools/test.sh` maps the changed files to crates and adds every crate that depends on one of them (`cargo tree --invert`). Changes to `Cargo.toml`, `Cargo.lock`, the toolchain or `tests/support/` test everything; docs, viewer and site changes test no Rust. The pinned worlds of `golden_world` take minutes, so they run only when the code that makes them changed. `tools/test.sh --list` only names the crates. Two full runs at the same time slow each other down more than they save.

Test builds are optimised (`[profile.test] opt-level = 2`), because unoptimised world generation dominates a run, and carry only line tables as debug data (`[profile.dev] debug = "line-tables-only"`): backtraces name file and line, and a build is several times smaller than with full debug data.

Measured on 2026-12-23 on a desktop in use (Ryzen 9 9950X3D, 32 threads):

| Run | Time |
|---|---|
| Everything from an empty `target/`: build, shared worlds, all tests | 7 min 20 s (v1.2.0: 38 min 17 s) |
| Everything again, nothing to build, shared worlds kept | 4 min 36 s, half of it the pinned worlds of `golden_world` |
| A change in `tektomancer-server` only, build included | 1 min 28 s |

## How a suite is written

`crates/tektomancer-npc/tests/it/` is the model. Every crate has one integration test program, `tests/it/main.rs` with a module per subject, or `tests/it.rs` when one file is enough. Separate programs exist only where a test needs a process of its own (`crates/tektomancer-settle/tests/memory.rs`) or stands for a contract of its own (`crates/tektomancer-server/tests/contract_kit.rs`). Unit tests stay in `src/` for private items.

1. **Whole outputs are pinned.** Tektomancer is deterministic to the byte, so one digest of a complete output replaces a page of assertions about it. `golden::check(name, cases)` compares each case with a line `<case>  <blake3>` of the crate's `tests/golden/<name>.txt`, and a failure names the case. After an intended change, run the test with `TEKTOMANCER_BLESS_GOLDEN=1` and read the diff: only the cases you meant to change may move.
2. **Rules are stated once,** where a digest cannot explain them: neighbours join without seams, every door opens on reachable ground, ties hold both ways, water in equals water out. They come from the chapters in [logic/](logic/).
3. **Arithmetic has hand-checked numbers,** as tables.
4. **Refusals have tables:** damaged and truncated files, limits, foreign or malformed input, and what must be left behind afterwards (nothing).

Tests share the big inputs (the worlds, `static` samples) and only read them. A copy that a test changes must not carry over what the original has cached, such as `TownPlan::looks`; `RUSTC_BOOTSTRAP=1 <test program> -Zunstable-options --shuffle` finds tests that depend on their order.

Not worth a test: calling a pure function twice, recomputing its formula, restating a constant, or bounds so loose that a wrong result passes them.

### Shared helpers

`tests/support/` holds what suites include with `#[path]`, once per test program:

| File | Use |
|---|---|
| `golden.rs` | `golden::check`, the pinned digests above |
| `world.rs` | `world::plain()`: MICRO, seed 42, default fine recipe, as `tektomancer generate` writes it; also `files`, `workspace` |
| `society.rs` | `society::settled()`: the same world after `tektomancer settle` and `tektomancer society build` |
| `temp.rs` | `Temp::new()`, a scratch directory that removes itself |
| `gate.rs` | `gate(name, budget_ms, work)`, the best of three runs against a wall-clock budget |

The two worlds live in `target/test-worlds/`. The first test program that asks builds a world under a file lock, and every other one reuses it. Its stamp is a hash of the code, data and assets of the crate that makes it and of every crate that one uses (`tektomancer` for the plain world, `tektomancer-people` for the settled one), so it is built again, in about two minutes, only after a change there. `TEKTOMANCER_TEST_WORLDS=<dir>` uses the worlds in another directory as they are. Tests only read them; a test that needs to change a world copies what it needs.

Synthetic inputs that several crates use are part of the libraries: `tektomancer_refine::synthetic`, `tektomancer_settle::synthetic`, `tektomancer_society::synthetic`, `tektomancer_fields::synthetic`, `tektomancer_town::samples`, `tektomancer_npc::sample`. There is no mocking framework, property-testing crate or snapshot crate; collaborators are real. HTTP tests send requests through the router in the same process; `crates/tektomancer-server/tests/it/socket.rs` uses a real loopback socket.

## Pinned files

| Files | What they pin | Refresh |
|---|---|---|
| `crates/*/tests/golden/*.txt`, `tests/golden/{arid,oblique}.txt` | outputs of one crate | `TEKTOMANCER_BLESS_GOLDEN=1` |
| `tests/golden/micro-42*.txt` | every file of the MICRO 42 world of the legacy generator and of recipes 5 to 9, with the Atlas 4K overview | `TEKTOMANCER_BLESS=1 cargo test --test golden_world`; recipe 5 is the output of v0.1 and must never be blessed again |
| `contract-kit/golden/`, `manifest.json`, `world.txt` | the `/v1` replies clients rely on | `TEKTOMANCER_BLESS_CONTRACT=1 cargo test --release -p tektomancer-server --test contract_kit` |
| `bindings/ts/`, `bindings/schema/` | TypeScript and JSON Schema of the API | `TEKTOMANCER_BLESS_BINDINGS=1 cargo test -p tektomancer-server --lib` |
| `bindings/schema-baseline/v1/` | the frozen shape of version 1 | `TEKTOMANCER_BLESS_SCHEMA_BASELINE=1 cargo test -p tektomancer-server --lib frozen_schemas`, in a commit of its own |

The MICRO pins are the determinism gate: CI checks them on Linux, macOS and Windows. New behaviour goes behind a new recipe ([logic/02](logic/02-area-generation.md) §fine-formation recipes), and the manifest is left out because it names the build.

## What covers what

| Crate | Unit | Integration | Lines | What it holds |
|---|---:|---:|---:|---|
| `tektomancer` | 14 | 8 | 448 | Exports of a small saved world in both looks; loading on demand, damaged and foreign worlds, a failed export that changes nothing |
| `tektomancer-art-import` | — | 12 | 914 | A run over generated raw images with its library and report; shadow, matte, fit and wall rules; bad files |
| `tektomancer-blocks` | — | 23 | 1,011 | Sixteen composed cells of the shared world (layout, rules, scene, claims); water, roads, crossings, towns and site entrances agree; cells are the same in any window |
| `tektomancer-cli` | — | 3 | 128 | What each command writes and what it refuses, as two tables |
| `tektomancer-core` | — | 29 | 1,282 | Every file format: one layout, its round trip, every cut and flipped byte refused; biome, water and id rules as tables |
| `tektomancer-dungeon` | — | 7 | 380 | Levels of both kinds and five sizes with their traps; reachability, exits, links between levels |
| `tektomancer-fields` | 12 | 12 | 885 | Drawn fields, windows and settlement cores; hedges with gates, windows that agree |
| `tektomancer-gen` | 192 | — | 7,550 | Unit tests beside the stages: 1,500 random small worlds through the drainage solver, stage outputs per recipe, every limit, damaged scratch files, publication |
| `tektomancer-ids` | — | 7 | 192 | Frozen hashes, keys and codes, ids as strings, portable maths |
| `tektomancer-midzoom` | 4 | 21 | 882 | Relief tiles, exports and road nodes; tiles join, water and ground are the battle map's |
| `tektomancer-names` | 4 | 9 | 498 | Names per culture and kind; valid, pronounceable, unblocked, distinct within their scope |
| `tektomancer-npc` | 7 | 25 | 839 | Everyone in five settlements, class sheets, single people; ties, ranks, the mix of work, SRD numbers and SRD-only content |
| `tektomancer-people` | 1 | 9 | 427 | Both files of `tektomancer society build`, town plans on real terrain; stale and damaged files |
| `tektomancer-refine` | 2 | 30 | 1,268 | Blocks of synthetic and generated worlds, tiles and statistics; seams, rivers, ground that follows its cells |
| `tektomancer-render` | 37 | — | 1,706 | Unit tests: overviews, area rows, channels, close relief and JSON of a synthetic 2 × 2 world; seams, overlays, limits |
| `tektomancer-scene` | — | 21 | 796 | Scenes and sidecars of the built-in maps; sight, cover and path cost on drawn maps; hostile documents |
| `tektomancer-server` | 63 | 64 | 3,647 | See [Server](#server) |
| `tektomancer-settle` | 5 | 41 | 1,542 | Every file, page, overlay and label of the generated and of four synthetic worlds; sites, roads, realms, memory ceiling |
| `tektomancer-society` | — | 17 | 725 | Histories, trade and gazetteer of synthetic societies; wars, treaties, succession and prices |
| `tektomancer-tactical` | — | 24 | 1,268 | Every built-in map in four looks, thinned libraries, the committed placeholder library; catalog rules, seams |
| `tektomancer-town` | 14 | 19 | 1,412 | Plans for every tier, function, wall, river and wealth case; whole blocks with both fills; reachability, docks, walls, materials |
| `tektomancer-ways` | 5 | 14 | 1,070 | Roads, bridges, fords and ferries on drawn terrain; crossings, grades, refusals |
| `tektomancer-wfc` | — | 6 | 235 | Solver results, repairs, limits and contradictions |
| root `tests/` | — | 11 | 536 | One program, `golden_world`: the MICRO pins, an arid world from generation to battle map (`arid_recipe7.rs`), a village served over HTTP (`e2e_village.rs`) |

The viewer has 86 Vitest tests in `apps/viewer/src/**/*.test.ts` and 6 `node:test` tests in `apps/viewer/scripts/`; `tools/art-gen/test/` has 55; `contract-kit/test/` has 5. React components have no tests.

### Server

`crates/tektomancer-server/tests/it/requests.txt` lists the requests, a line each under a heading; `table.rs` sends them through the router against the shared worlds and pins status, error code or content type, the cache headers and the body. `rules.rs` holds what must agree between replies, `serving.rs` caching and revalidation, `jobs.rs` bakes and prefetch, `limits.rs` admission and memory, `schemas.rs` one body of each kind against its served schema, `socket.rs` timeouts and connection limits.

`src/bindings.rs` and `src/schema/tests.rs` compare the generated TypeScript and JSON Schemas with the committed files, and hold every frozen schema to its shape: a removed property, a newly required one, a changed type or a value added to a closed enum fails unless the version of its family was raised ([versioning.md](versioning.md)).

### Contract kit

`contract-kit/` ([README](../../contract-kit/README.md)) pins the bytes a client such as DiceMaster may rely on. `crates/tektomancer-server/tests/contract_kit.rs` replays every case of `manifest.json` in this process against the settled MICRO world with the server's default settings, and checks that every stable route of [versioning.md](versioning.md) has a case. Against a running server, `node contract-kit/check.mjs --base <url>` does the same.

## Release gates

A gate is an ignored test named `gate_<name>` that prints `GATE <name> <measured_ms> <budget_ms>`. `tools/release-gates.sh` runs all of them in release mode, one at a time, and writes `target/release-gates/receipt-<commit>.md`; a missing gate fails the receipt. The names it expects are listed at its top. `--with-benches` adds the budget of the coarse continent stage (`crates/tektomancer-gen/benches/continent_stage.rs`). CI does not run gates.

## CI

`.github/workflows/ci.yml`, on every push and pull request:

| Job | Runner | Runs |
|---|---|---|
| `test` | Ubuntu, macOS and Windows, stable toolchain | `cargo test --workspace --all-features --no-fail-fast` |
| `msrv` | Ubuntu, Rust 1.96.1 | `cargo check --workspace --all-targets --all-features --locked` |
| `lint` | Ubuntu, stable | `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` |
| `deny` | Ubuntu | licences, bans, advisories and sources (`deny.toml`) |
| `viewer` | Ubuntu, Node 26 | `npm ci`, licences, typecheck, lint, tests, build |

`.github/workflows/release.yml`, on `v*` tags and by hand as a dry run:

| Job | Runs |
|---|---|
| `verify` | tag equals the version, `tools/release.sh --check`, a `CHANGELOG.md` section exists, fmt, clippy, `cargo test --workspace --locked` |
| `binaries` | release builds for Linux (x86-64, Arm), macOS and Windows, `tools/smoke-binaries.sh`, packages |
| `image` | `tools/docker-smoke.sh`, then a two-architecture image; pushed only on a real tag |
| `release` | checksums, notes, a draft release |

Not run by CI: ignored tests, benches, and the art tooling's tests.

## Judging a suite

Line coverage says what ran, not what was checked. When the suites were rewritten (2026-12-23) they were compared by planted faults: a copy of the workspace carries thousands of small switchable mistakes (`<` for `<=`, `+` for `-`, a constant off by one), and each is switched on alone while the tests that reach it run. A new suite was accepted once it caught every fault the old one caught.

Of 3,124 faults sampled over all 23 crates the new suites catch three quarters. Where the old suite was measured in full, the new one is stronger: 2,504 of 2,872 faults against 1,881 of 2,889 in the drainage solver, 158 of 193 against 94 in `tektomancer-npc`.
