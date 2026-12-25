//! Wire types of `POST /v1/tactical/prefetch` (see [`super::prefetch`]).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Body of `POST /v1/tactical/prefetch` (TS `PrefetchRequest`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrefetchRequest {
    /// Centre cell column.
    pub gx: u32,
    /// Centre cell row.
    pub gy: u32,
    /// Rings of neighbours to warm, 1–2 (default 1: the 8 neighbours).
    #[serde(default)]
    #[ts(optional)]
    pub radius: Option<u32>,
    /// Pixels per square of the images to warm (the cell route's options;
    /// default 128).
    #[serde(default)]
    #[ts(optional)]
    pub ppsq: Option<u32>,
    /// Warm the demo-overlay blocks instead (`?demo_overlays=1`).
    #[serde(default)]
    #[ts(optional)]
    pub demo_overlays: Option<bool>,
}

/// What happened to one neighbour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PrefetchStatus {
    /// Added to the queue.
    Queued,
    /// Already queued or warming.
    Pending,
    /// The queue was full.
    Dropped,
}

/// One neighbour of a prefetch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
pub struct PrefetchCell {
    /// Cell column.
    pub gx: u32,
    /// Cell row.
    pub gy: u32,
    /// Queue outcome.
    pub status: PrefetchStatus,
    /// Whether its image pyramid warms too (else JSON and blocks only).
    pub image: bool,
}

/// `202` body of `POST /v1/tactical/prefetch` (TS `PrefetchAccepted`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
pub struct PrefetchAccepted {
    /// The radius used.
    pub radius: u32,
    /// The ppsq warmed.
    pub ppsq: u32,
    /// The neighbours inside the world, nearest ring first, row-major.
    pub cells: Vec<PrefetchCell>,
    /// Cells waiting after this request.
    pub queue_len: u32,
}
