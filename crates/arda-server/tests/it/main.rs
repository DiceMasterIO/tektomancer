//! Integration tests of the `/v1` service: requests go through the router
//! in this process, over the worlds of `tests/support`.
#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

#[path = "../../../../tests/support/gate.rs"]
mod gate;
mod gates;
#[path = "../../../../tests/support/golden.rs"]
mod golden;
mod http;
mod jobs;
mod limits;
mod rules;
mod schemas;
mod serving;
#[path = "../../../../tests/support/society.rs"]
mod society;
mod socket;
mod table;
#[path = "../../../../tests/support/temp.rs"]
mod temp;
