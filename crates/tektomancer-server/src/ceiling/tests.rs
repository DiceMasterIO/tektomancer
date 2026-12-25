use super::*;
use crate::{ServerConfig, MEMORY_CEILING_BYTES};

/// What a MICRO world and one of 500 x 1,000 km hold.
const MICRO: Resident = resident([89, 20, 4, 73]);
const FULL: Resident = resident([89, 773, 85, 462]);

const fn resident([library, society, shore, plans]: [u64; 4]) -> Resident {
    Resident {
        library: library * MIB,
        society: society * MIB,
        shore: shore * MIB,
        plans: plans * MIB,
    }
}

fn config(ceiling_mib: Option<u64>, bake_workers: usize) -> ServerConfig {
    let mut c = ServerConfig::new("world".into());
    c.memory_ceiling = ceiling_mib.map(|mib| mib * MIB);
    c.bake_workers = bake_workers;
    c
}

/// Every budget, and the worst case of them all; bytes in MiB.
fn budgets(c: &ServerConfig) -> [u64; 17] {
    let mib = |bytes: usize| bytes as u64 / MIB;
    let (q, t, p) = (&c.query, &c.tactical, &c.pipeline);
    [
        mib(q.area_bytes),
        mib(q.fine_bytes),
        mib(q.derived_bytes),
        mib(c.overview.cache_bytes),
        mib(c.relief.cache_bytes),
        mib(t.render_cache_bytes),
        mib(t.pyramid_cache_bytes),
        mib(t.encoded_cache_bytes),
        t.max_render_px,
        c.serve.max_connections as u64,
        c.area_builds as u64,
        p.compose_slots as u64,
        mib(p.composed_cache_bytes),
        p.refined_blocks as u64,
        p.plan_cache_bytes / MIB,
        c.bake_result_mib as u64,
        c.admitted_bytes() / MIB,
    ]
}

/// The floors of API.md § Memory ceiling, the budgets 62 % of the way up,
/// and the defaults, which no ceiling and a roomy one leave alone.
#[test]
fn a_ceiling_scales_every_budget() {
    let fitted = |ceiling| budgets(&fit(&config(ceiling, 1), &MICRO).unwrap());
    let floors = [
        64, 32, 32, 32, 32, 96, 128, 32, 23_660_516, 8, 1, 2, 32, 64, 128, 363, 4_893,
    ];
    let between = [
        183, 91, 91, 91, 91, 513, 684, 111, 71_503_765, 22, 1, 2, 171, 183, 525, 376, 10_444,
    ];
    let px = 96 << 20;
    let defaults = [
        256, 128, 128, 128, 128, 768, 1_024, 160, px, 32, 2, 2, 256, 256, 768, 384, 14_422,
    ];
    let least = smallest(&config(None, 1), &MICRO).div_ceil(MIB);
    assert_eq!(fitted(Some(least)), floors);
    assert_eq!(fitted(Some(11_000)), between);
    assert_eq!([fitted(Some(65_536)), fitted(None)], [defaults; 2]);
    assert_eq!(config(None, 1).ceiling(), MEMORY_CEILING_BYTES);
}

/// Admission passes whatever the fit gives, and less than the least ceiling
/// is refused by name.
#[test]
fn a_fitted_worst_case_stays_under_its_ceiling() {
    let mut idle = config(None, 0);
    idle.prefetch_workers = 0;
    for resident in [MICRO, FULL] {
        for mut c in [config(None, 1), config(None, 0), idle.clone()] {
            let least = smallest(&c, &resident);
            for ceiling in (least..16 << 30).step_by(97 << 20) {
                c.memory_ceiling = Some(ceiling);
                let fitted = fit(&c, &resident).unwrap();
                fitted.admit().unwrap();
                fitted.admit_resident(&resident).unwrap();
                assert!(fitted.tactical.max_render_px >= ONE_CELL_64_PX);
            }
            c.memory_ceiling = Some(least - 1);
            let refusal = fit(&c, &resident).unwrap_err().to_string();
            let named = format!("is below the {} MiB", least.div_ceil(MIB));
            assert!(refusal.contains(&named), "{refusal}");
        }
    }
}

#[test]
fn budgets_set_by_a_flag_are_kept() {
    let mut c = config(Some(9_000), 1);
    c.query.area_bytes = 200 << 20;
    c.query.fine_bytes = 300 << 20;
    c.serve.max_connections = 12;
    c.bake_result_mib = 400;
    c.pinned = Pinned {
        area_cache: true,
        fine_cache: true,
        max_connections: true,
        bake_result: true,
    };
    let fitted = fit(&c, &FULL).unwrap();
    fitted.admit_resident(&FULL).unwrap();
    let kept = [0, 1, 9, 15].map(|i| budgets(&fitted)[i]);
    assert_eq!(kept, [200, 300, 12, 400]);
}

/// API.md § Memory ceiling quotes these for DiceMaster, which bakes nothing.
#[test]
fn the_documented_least_ceilings_hold() {
    let least = [FULL, MICRO].map(|r| smallest(&config(None, 0), &r));
    assert_eq!(least.map(|bytes| bytes.div_ceil(MIB)), [5_505, 4_282]);
}

/// The plans drawn at the start fit what is left without the largest one.
#[test]
fn the_warm_up_has_a_plan_budget() {
    let without = Resident { plans: 0, ..FULL };
    let budget = |mib| warm_plan_budget(&config(Some(mib), 0), &without) / MIB;
    assert_eq!([4_000, 6_000, 60_000].map(budget), [128, 201, 768]);
}
