//! What each ground key is to the compositor: how it stands at a border,
//! how much of the climate tint it takes and whether its edge is crisp.

/// How much a ground key stands up over its neighbours at a border:
/// 2 for vegetation, 1 for loose ground, 0 for hard or laid surfaces.
#[must_use]
pub fn cover_class(key: &str) -> u8 {
    match key {
        "grass" | "meadow" | "pasture" | "heath" | "scrub" | "moss" | "forest_floor"
        | "leaf_litter" | "marsh" | "reed_bed" => 2,
        "dirt" | "mud" | "sand" | "gravel" | "packed_earth" | "farmland" | "scree" | "snow"
        | "mudflat" | "cave_floor" => 1,
        // Laid surfaces hold their edges against loose ground.
        "cobbles" | "flagstone" | "stone_floor" | "planks" | "rug" => 1,
        _ => 0,
    }
}

/// How much of the climate dryness tint a ground key takes: living turf
/// all of it, wet or worked ground half, bare earth a little, stone,
/// sand, water, snow and laid surfaces none.
#[must_use]
pub fn dry_share(key: &str) -> f32 {
    match key {
        "grass" | "meadow" | "pasture" | "heath" | "scrub" | "moss" | "forest_floor"
        | "leaf_litter" => 1.0,
        "marsh" | "reed_bed" | "farmland" | "stubble" | "fallow" => 0.5,
        "dirt" | "packed_earth" | "trail" | "mud" => 0.25,
        _ => 0.0,
    }
}

/// Worked parcels whose edges are drawn crisp: a ploughed field, stubble
/// or fallow ends in a clean line along its headland or hedge, while
/// natural ground keeps its wandering, painted borders.
#[must_use]
pub fn crisp_edge(key: &str) -> bool {
    matches!(key, "farmland" | "stubble" | "fallow")
}
