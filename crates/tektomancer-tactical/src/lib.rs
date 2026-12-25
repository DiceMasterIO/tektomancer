//! Tactical battle maps for tektomancer: the asset catalogue format, its validator,
//! a code-generated placeholder library, the layout input type and a
//! deterministic compositor with a lighting pass (goals 58–63).
//!
//! The catalogue format is documented in `crates/tektomancer-tactical/README.md`.

#![deny(unsafe_code)]
pub mod catalog;
pub mod compose;
pub mod error;
pub mod layout;
pub mod layouts;
pub mod library;
pub mod library_stack;
pub mod noise;
pub mod placeholders;
pub mod raster;
pub mod sight;
pub mod substitute;
pub mod validate;

pub use catalog::{Asset, AssetClass, Catalog, Layer, WallRole};
pub use compose::world_tint::WorldTint;
pub use compose::{render, render_region, render_region_tinted, render_with, RenderOptions, Style};
pub use error::TacticalError;
pub use layout::TacticalLayout;
pub use library::Library;
pub use raster::Rgba;
pub use validate::{Issue, Rule, Thresholds};
