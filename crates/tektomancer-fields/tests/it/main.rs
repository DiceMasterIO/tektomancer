//! Tactical countryside (logic/09, logic/17 §land-fields).
#![allow(
    clippy::unwrap_used,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

#[path = "../../../../tests/support/golden.rs"]
mod golden;
mod pinned;
mod rules;
mod seams;

use tektomancer_fields::geom::SQUARE_M;
use tektomancer_fields::synthetic::Scenario;
use tektomancer_fields::{generate, FieldsWindow};

/// The `w` x `h` window `(dx, dy)` squares from the scenario's origin.
fn window(s: &Scenario, (dx, dy): (i64, i64), w: u32, h: u32) -> FieldsWindow {
    let at = |m: f64, d: i64| m + d as f64 * SQUARE_M;
    let origin = [at(s.origin_m[0], dx), at(s.origin_m[1], dy)];
    generate(&s.inputs(), origin, w, h, 42).unwrap()
}

/// The scenario's own window.
fn whole(s: &Scenario) -> FieldsWindow {
    window(s, (0, 0), s.w, s.h)
}
