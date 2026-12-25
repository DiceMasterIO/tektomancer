//! Integration tests of the art importer.
#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss
)]

#[path = "../../../../tests/support/golden.rs"]
mod golden;
#[path = "../../../../tests/support/temp.rs"]
mod temp;

mod cuts;
mod fixtures;
mod pinned;
mod refuse;

use std::path::PathBuf;

fn placeholder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/tactical/placeholder")
}
