//! Input guards for the overlay (review round 2, #12): the overlay reads
//! `society/` files that may be stale, truncated or hostile, so sizes and
//! positions are checked before any indexing or metre → pixel arithmetic,
//! and the scratch directory is created exclusively.

use super::Society;
use crate::error::SettleError;
use std::path::{Path, PathBuf};

fn bad(reason: &'static str) -> SettleError {
    SettleError::Format {
        path: "society overlay".into(),
        reason,
    }
}

/// Refuses inputs `draw` cannot index or scale: an empty grid, rasters of
/// another size, and positions off the world (which overflow the metre →
/// pixel arithmetic or draw lines billions of pixels long).
///
/// # Errors
/// [`SettleError::Format`].
pub fn check(soc: &Society) -> Result<(), SettleError> {
    let (gw, gh) = soc.size;
    let n = gw.checked_mul(gh).ok_or(bad("grid size"))?;
    if n == 0 || soc.codes.len() != n || soc.realm_map.len() != n {
        return Err(bad("rasters are empty or of different sizes"));
    }
    let ui = |v: usize| i64::try_from(v).unwrap_or(i64::MAX);
    let (xmax, ymax) = (ui(gw).saturating_mul(100), ui(gh).saturating_mul(100));
    let on = |m: [i64; 2]| (0..=xmax).contains(&m[0]) && (0..=ymax).contains(&m[1]);
    let roads = &soc.roads;
    let mut points = soc
        .settlements
        .settlements
        .iter()
        .map(|s| [s.x_m, s.y_m])
        .chain(
            roads
                .roads
                .iter()
                .flat_map(|r| r.segments.iter().flatten().copied()),
        )
        .chain(roads.crossings.iter().map(|x| [x.x_m, x.y_m]))
        .chain(roads.passes.iter().map(|p| [p.x_m, p.y_m]));
    if points.any(|p| !on(p)) {
        return Err(bad("a position lies off the world"));
    }
    Ok(())
}

/// A fresh private scratch directory under `base`. `create_dir` refuses a
/// path that already exists (a directory or symlink planted at the
/// predictable name), and the next name is tried.
///
/// # Errors
/// [`SettleError::Io`] when every name is taken.
pub fn scratch_dir(base: &Path) -> Result<PathBuf, SettleError> {
    let pid = std::process::id();
    let mut last = None;
    for k in 0..64_u32 {
        let dir = base.join(format!("tektomancer-settle-render-{pid}-{k}"));
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) => last = Some((dir, e)),
        }
    }
    let (dir, e) = last.unwrap_or_else(|| {
        (
            base.to_path_buf(),
            std::io::Error::other("no scratch directory"),
        )
    });
    Err(SettleError::io(&dir, e))
}
