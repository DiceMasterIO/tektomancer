//! Footprint quadrature and bilinear reads of the saved 100 m cell fields
//! (wetness, moisture, forest, climate, lake surfaces and shore classes)
//! around an absolute fine position.

use tektomancer_core::TerrainKind;

use super::{SavedFields, SavedMaterial, CELL_UM};
use crate::atlas::{invalid, sample_index, AxisKernel, SAMPLE_SIDE};
use crate::RenderError;
use tektomancer_core::fixed::round_ratio;

pub(super) fn equivalent_delta(
    high: i32,
    low: i32,
    separation_um: i128,
) -> Result<i64, RenderError> {
    if separation_um <= 0 {
        return Err(invalid("fine derivative has zero physical baseline"));
    }
    let numerator = i128::from(high) - i128::from(low);
    let equivalent = round_ratio(numerator * 2 * CELL_UM, separation_um);
    i64::try_from(equivalent).map_err(|_| invalid("fine derivative overflow"))
}

pub(super) fn axis_positions(
    kernel: AxisKernel,
    origin: i128,
    spacing: u32,
) -> Result<(i128, i128, u32), RenderError> {
    match kernel {
        AxisKernel::Linear {
            low,
            high_weight,
            denominator,
        } => {
            let numerator =
                (i128::from(low) * i128::from(denominator) + i128::from(high_weight)) * CELL_UM;
            let p = origin + round_ratio(numerator, i128::from(denominator));
            Ok((p, p, 1))
        }
        AxisKernel::Box { start, end } => {
            let a = origin + (i128::from(start) * CELL_UM - CELL_UM / 2);
            let b = origin + (i128::from(end) * CELL_UM - CELL_UM / 2);
            let count = u32::try_from(((b - a) + i128::from(spacing) - 1) / i128::from(spacing))
                .map_err(|_| invalid("fine box quadrature count overflow"))?;
            Ok((a, b, count.max(1)))
        }
    }
}

pub(super) fn position(start: i128, span: i128, index: u32, count: u32) -> i128 {
    if count == 1 && span == 0 {
        start
    } else {
        start + round_ratio((i128::from(index) * 2 + 1) * span, i128::from(count) * 2)
    }
}

/// The four saved cells around a point as sample indices with their bilinear
/// area weights (µm², summing to `CELL_UM²`), west cells first; `errors`
/// name the x and y conversions of the layer being read.
fn cells_around(
    x: i128,
    y: i128,
    (ox, oy): (i128, i128),
    [x_error, y_error]: [&'static str; 2],
) -> Result<[(usize, i128); 4], RenderError> {
    let qx = (x - ox).div_euclid(CELL_UM).clamp(-1, 511);
    let qy = (y - oy).div_euclid(CELL_UM).clamp(-1, 511);
    let fx = (x - ox - qx * CELL_UM).clamp(0, CELL_UM);
    let fy = (y - oy - qy * CELL_UM).clamp(0, CELL_UM);
    let mut cells = [(0, 0); 4];
    let corners = [(qx, CELL_UM - fx), (qx + 1, fx)]
        .into_iter()
        .flat_map(|x| [(qy, CELL_UM - fy), (qy + 1, fy)].map(|y| (x, y)));
    for (cell, ((cx, wx), (cy, wy))) in cells.iter_mut().zip(corners) {
        let index = sample_index(
            i16::try_from(cx).map_err(|_| invalid(x_error))?,
            i16::try_from(cy).map_err(|_| invalid(y_error))?,
        )?;
        *cell = (index, wx * wy);
    }
    Ok(cells)
}

/// A bilinear area weight as Q12.
fn q12_weight(area: i128) -> i64 {
    i64::try_from(area * 4_096 / (CELL_UM * CELL_UM)).unwrap_or(0)
}

/// Bilinear weights (Q12) of the stored shore classes around a point,
/// indexed by class; all zero without a shore layer.
pub(super) fn shore_near(
    x: i128,
    y: i128,
    origin: (i128, i128),
    shore: &[u8],
) -> Result<[i64; 8], RenderError> {
    let mut mix = [0_i64; 8];
    if shore.len() != SAMPLE_SIDE * SAMPLE_SIDE {
        return Ok(mix);
    }
    let errors = ["shore x conversion", "shore y conversion"];
    for (i, area) in cells_around(x, y, origin, errors)? {
        let class = usize::from(shore[i]).min(7);
        mix[class] += q12_weight(area);
    }
    Ok(mix)
}

/// Distance in micrometres from a point to the nearest dry sample node within
/// four cells, or `None` when none lies that near (or no class layer is
/// saved). Open sea far from any shore has no nearest land.
pub(super) fn land_distance_um(
    x: i128,
    y: i128,
    origin: (i128, i128),
    classes: &[TerrainKind],
) -> Result<Option<i128>, RenderError> {
    if classes.len() != SAMPLE_SIDE * SAMPLE_SIDE {
        return Ok(None);
    }
    let (cx0, cy0) = (
        (x - origin.0).div_euclid(CELL_UM),
        (y - origin.1).div_euclid(CELL_UM),
    );
    let mut best: Option<i128> = None;
    for cy in cy0 - 3..=cy0 + 4 {
        for cx in cx0 - 3..=cx0 + 4 {
            if !(-1..=512).contains(&cx) || !(-1..=512).contains(&cy) {
                continue;
            }
            let i = sample_index(
                i16::try_from(cx).map_err(|_| invalid("land x conversion"))?,
                i16::try_from(cy).map_err(|_| invalid("land y conversion"))?,
            )?;
            if classes[i] != TerrainKind::Land {
                continue;
            }
            let (dx, dy) = (origin.0 + cx * CELL_UM - x, origin.1 + cy * CELL_UM - y);
            let d2 = dx * dx + dy * dy;
            best = Some(best.map_or(d2, |b| b.min(d2)));
        }
    }
    Ok(best.map(i128::isqrt))
}

/// Recipe-7 arid water around a point: bilinear Q12 weights of saline lake,
/// salt crust and mudflat cells, and whether all four cells are land (dry
/// ground below sea level inside the continent is land, not sea).
#[derive(Clone, Copy)]
pub(super) struct AridMix {
    pub saline: i64,
    pub crust: i64,
    pub mudflat: i64,
    pub inland: bool,
}

pub(super) fn salt_near(
    x: i128,
    y: i128,
    origin: (i128, i128),
    saved: &SavedFields<'_>,
) -> Result<AridMix, RenderError> {
    let mut mix = AridMix {
        saline: 0,
        crust: 0,
        mudflat: 0,
        inland: true,
    };
    let errors = ["salt x conversion", "salt y conversion"];
    for (i, area) in cells_around(x, y, origin, errors)? {
        let w = q12_weight(area);
        match saved.salt.get(i).copied() {
            Some(crate::atlas::SALT_SALINE_LAKE) => mix.saline += w,
            Some(crate::atlas::SALT_CRUST) => mix.crust += w,
            Some(crate::atlas::SALT_MUDFLAT) => mix.mudflat += w,
            _ => {}
        }
        mix.inland &= saved.classes.get(i) == Some(&TerrainKind::Land);
    }
    Ok(mix)
}

/// The arid mix around a point, or `None` for worlds without arid water.
pub(super) fn arid_near(
    x: i128,
    y: i128,
    origin: (i128, i128),
    saved: &SavedFields<'_>,
) -> Result<Option<AridMix>, RenderError> {
    (!saved.salt.is_empty())
        .then(|| salt_near(x, y, origin, saved))
        .transpose()
}

/// Highest saved lake surface among the (up to) four cells around a point.
/// A sub-sample is lake water where the fine ground lies below it, so lake
/// shorelines follow the 39 m field (logic/04 §atlas-formed lakes).
pub(super) fn lake_surface_near(
    x: i128,
    y: i128,
    origin: (i128, i128),
    lake_surface: &[i32],
) -> Result<Option<i32>, RenderError> {
    let mut best: Option<i32> = None;
    for (i, _) in cells_around(x, y, origin, ["lake x conversion", "lake y conversion"])? {
        let s = lake_surface[i];
        if s != i32::MIN {
            best = Some(best.map_or(s, |b| b.max(s)));
        }
    }
    Ok(best)
}

/// Saved mean annual temperature interpolated over land cells and lapsed at
/// 6.5 C/km from the interpolated saved cell height to the fine height
/// (logic/04 §atlas-formed snow).
pub(super) fn saved_temperature(
    x: i128,
    y: i128,
    origin: (i128, i128),
    classes: &[TerrainKind],
    climate: (&[i16], &[i32]),
    fine_height_mm: i32,
) -> Result<i32, RenderError> {
    let (temperature, heights) = climate;
    if temperature.len() != classes.len() || heights.len() != classes.len() {
        return Err(invalid("fine saved climate has wrong dimensions"));
    }
    let (mut t_sum, mut h_sum, mut w_sum) = (0_i128, 0_i128, 0_i128);
    let errors = ["climate x conversion", "climate y conversion"];
    for (i, w) in cells_around(x, y, origin, errors)? {
        if classes[i] == TerrainKind::Land {
            t_sum += i128::from(temperature[i]) * w;
            h_sum += i128::from(heights[i]) * w;
            w_sum += w;
        }
    }
    if w_sum == 0 {
        return Ok(1_500 - i32::try_from(i64::from(fine_height_mm) * 65 / 100_000).unwrap_or(0));
    }
    let t = t_sum / w_sum;
    let h = h_sum / w_sum;
    let lapse = (i128::from(fine_height_mm) - h) * 65 / 100_000;
    i32::try_from(t - lapse).map_err(|_| invalid("temperature overflow"))
}

pub(super) fn saved_material(
    x: i128,
    y: i128,
    origin: (i128, i128),
    classes: &[TerrainKind],
    wetness: &[u8],
    moisture: &[u8],
    forest_density: &[u8],
) -> Result<Option<SavedMaterial>, RenderError> {
    if classes.len() != SAMPLE_SIDE * SAMPLE_SIDE
        || wetness.len() != classes.len()
        || moisture.len() != classes.len()
        || forest_density.len() != classes.len()
    {
        return Err(invalid("fine saved context has wrong dimensions"));
    }
    let mut sum = [0_i128; 3];
    let mut weight_sum = 0_i128;
    let errors = ["wetness x conversion", "wetness y conversion"];
    for (i, w) in cells_around(x, y, origin, errors)? {
        if classes[i] == TerrainKind::Land {
            sum[0] += i128::from(wetness[i]) * w;
            sum[1] += i128::from(moisture[i]) * w;
            sum[2] += i128::from(forest_density[i]) * w;
            weight_sum += w;
        }
    }
    if weight_sum == 0 {
        Ok(None)
    } else {
        let read = |v: i128| {
            u8::try_from((v + weight_sum / 2) / weight_sum)
                .map_err(|_| invalid("material interpolation overflow"))
        };
        Ok(Some(SavedMaterial {
            wetness: read(sum[0])?,
            moisture: read(sum[1])?,
            forest_density: read(sum[2])?,
            shore: [0; 8],
        }))
    }
}
