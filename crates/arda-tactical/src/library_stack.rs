//! Layered libraries: an imported art library over the placeholder one, so
//! every asset the new library lacks falls back per id (goal 60: art can
//! be swapped, and swapped in piecemeal, without a rebuild).
//!
//! A stack is written `top:…:bottom`, like `PATH`; the leftmost library wins.
//! Windows drive prefixes (`C:\…`) stay part of their path (see [`stack_dirs`]).
//! Fallback is resolved per *thing the compositor picks among*, so styles
//! never mix inside one pick:
//! - props and vegetation: per asset family (an id and its `.alt<N>`
//!   takes), so a layer's takes of `prop.barrel` all shadow the lower
//!   layers' `prop.barrel` and its takes;
//! - ground and water textures: per `ground` key (a key's variants all come
//!   from the highest library that paints that key);
//! - wall pieces: per kit and role (a kit missing `post` in the new library
//!   keeps the placeholder `post`).

use crate::catalog::{Asset, AssetClass, Catalog, WallRole};
use crate::error::TacticalError;
use crate::library::{family_base, read_catalog, Library};
use crate::raster::Rgba;
use crate::validate::{Rule, MAX_FOOTPRINT_SQUARES};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Largest side, in pixels, a lower layer's image may be rescaled to: the
/// sprite bound of the footprint cap ([`MAX_FOOTPRINT_SQUARES`] squares at
/// 128 px). A top layer with a large `pixels_per_square` could otherwise
/// blow every placeholder asset up past what the cap keeps cached sprites to.
pub const MAX_RESCALED_SIDE_PX: u32 = MAX_FOOTPRINT_SQUARES * 128;

/// Separator between the layers of a library stack.
pub const STACK_SEPARATOR: char = ':';

/// The directories named by `spec`, top first. A path that exists as a
/// directory is taken whole, even if it contains the separator.
///
/// A Windows drive prefix is not a separator: `C:\art:D:/base` names
/// `C:\art` and `D:/base`. A one-letter part (optionally behind a `\\?\`
/// or `\\.\` device prefix) followed by a part starting with `\` or `/` is
/// rejoined, on every platform, so a stack means the same everywhere.
#[must_use]
pub fn stack_dirs(spec: &Path) -> Vec<PathBuf> {
    if spec.is_dir() {
        return vec![spec.to_path_buf()];
    }
    let text = spec.to_string_lossy();
    let mut dirs: Vec<String> = Vec::new();
    let mut parts = text.split(STACK_SEPARATOR).peekable();
    while let Some(part) = parts.next() {
        let mut dir = part.to_string();
        if is_drive(part) && parts.peek().is_some_and(|n| n.starts_with(['\\', '/'])) {
            dir.push(STACK_SEPARATOR);
            dir.push_str(parts.next().unwrap_or_default());
        }
        if !dir.is_empty() {
            dirs.push(dir);
        }
    }
    dirs.into_iter().map(PathBuf::from).collect()
}

/// Whether `part` is a bare drive letter, as in `C` of `C:\`, possibly behind
/// a `\\?\` (verbatim) or `\\.\` (device) prefix.
fn is_drive(part: &str) -> bool {
    let letter = part
        .strip_prefix(r"\\?\")
        .or_else(|| part.strip_prefix(r"\\.\"))
        .unwrap_or(part);
    letter.len() == 1 && letter.bytes().all(|b| b.is_ascii_alphabetic())
}

/// What decides whether a lower library's asset is shadowed by a higher one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Slot {
    Id(String),
    Ground(String),
    Wall(String, WallRole),
    /// An effect set: every numbered variant of `effect.<name>`.
    Effect(String),
}

fn slot(a: &Asset) -> Slot {
    match (&a.ground, &a.wall) {
        (Some(key), _) if a.class.is_texture() => Slot::Ground(key.clone()),
        (_, Some(w)) if a.class == AssetClass::Wall => Slot::Wall(w.kit.clone(), w.role),
        _ if a.class.is_effect() => Slot::Effect(crate::library::effect_base(&a.id).to_string()),
        _ => Slot::Id(family_base(&a.id).to_string()),
    }
}

impl Library {
    /// Loads a library or a `top:…:bottom` stack of libraries (see the
    /// module docs for the fallback rules). Each layer is validated on its
    /// own, then the merged library is validated again.
    ///
    /// # Errors
    /// I/O, schema or validation errors of any layer or of the merge.
    pub fn load_stack(spec: &Path) -> Result<Self, TacticalError> {
        let dirs = stack_dirs(spec);
        match dirs.as_slice() {
            [] => Err(TacticalError::Options(format!(
                "empty library stack `{}`",
                spec.display()
            ))),
            [one] => Self::load(one),
            _ => {
                let layers = dirs
                    .iter()
                    .map(|d| Self::load_layer(d).map_err(|e| layer_error(d, e)))
                    .collect::<Result<Vec<_>, _>>()?;
                Self::layered(&layers)
            }
        }
    }

    /// Loads one layer of a stack: every rule applies except `wall_kit`,
    /// because an upper layer may hold part of a kit and take the other
    /// roles from below. The merged stack is checked in full.
    ///
    /// # Errors
    /// I/O, schema or validation errors.
    pub fn load_layer(dir: &Path) -> Result<Self, TacticalError> {
        Self::load_checked(dir, |i| i.rule != Rule::WallKit)
    }

    /// Merges loaded libraries, top first. Lower layers' images are
    /// rescaled to the top layer's `pixels_per_square` when it differs.
    ///
    /// # Errors
    /// [`TacticalError::Invalid`] if the merged catalogue fails validation.
    pub fn layered(layers: &[Self]) -> Result<Self, TacticalError> {
        let Some(top) = layers.first() else {
            return Err(TacticalError::Options("no library layers".into()));
        };
        let ppsq = top.ppsq();
        let mut taken = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut assets = Vec::new();
        let mut images = BTreeMap::new();
        let mut vocab = top.catalog.vocabulary.clone();
        for layer in layers {
            let fresh: BTreeSet<Slot> = layer
                .catalog
                .assets
                .iter()
                .map(slot)
                .filter(|s| !taken.contains(s))
                .collect();
            for a in &layer.catalog.assets {
                if !fresh.contains(&slot(a)) || !ids.insert(a.id.clone()) {
                    continue;
                }
                if let Some(img) = layer.image(&a.id) {
                    images.insert(a.id.clone(), rescale(img, a, ppsq)?);
                }
                assets.push(a.clone());
            }
            taken.extend(fresh);
            vocab.merge(&layer.catalog.vocabulary);
        }
        let names: Vec<&str> = layers.iter().map(|l| l.catalog.library.as_str()).collect();
        let versions: Vec<&str> = layers
            .iter()
            .map(|l| l.catalog.library_version.as_str())
            .collect();
        let catalog = Catalog {
            format_version: top.catalog.format_version,
            library: names.join(":"),
            library_version: versions.join(":"),
            pixels_per_square: ppsq,
            vocabulary: vocab,
            assets,
        };
        Self::from_parts(catalog, images)
    }
}

/// Loads only the catalogues of a stack, top first, for coverage reports.
///
/// # Errors
/// I/O or schema errors.
pub fn read_stack_catalogs(spec: &Path) -> Result<Vec<Catalog>, TacticalError> {
    stack_dirs(spec).iter().map(|d| read_catalog(d)).collect()
}

fn layer_error(dir: &Path, e: TacticalError) -> TacticalError {
    match e {
        TacticalError::Invalid(issues) => TacticalError::Layout {
            layout: format!("library stack layer {}", dir.display()),
            message: format!(
                "failed validation with {} issue(s):\n{}",
                issues.len(),
                issues
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
        },
        other => other,
    }
}

fn rescale(img: &Rgba, a: &Asset, ppsq: u32) -> Result<Rgba, TacticalError> {
    let side = |squares: u32| squares.checked_mul(ppsq).filter(|&px| px > 0);
    let (Some(w), Some(h)) = (side(a.footprint.w), side(a.footprint.h)) else {
        return Err(too_large(a, ppsq));
    };
    if (img.width, img.height) == (w, h) {
        return Ok(img.clone());
    }
    if w > MAX_RESCALED_SIDE_PX || h > MAX_RESCALED_SIDE_PX {
        return Err(too_large(a, ppsq));
    }
    Ok(img.resized(w, h))
}

fn too_large(a: &Asset, ppsq: u32) -> TacticalError {
    TacticalError::Options(format!(
        "library stack: {} ({}x{} squares) at the top layer's {ppsq} px/square exceeds \
         the {MAX_RESCALED_SIDE_PX} px rescale limit per side",
        a.id, a.footprint.w, a.footprint.h
    ))
}
