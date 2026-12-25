//! Immutable, absolute-coordinate fine terrain samples.
//!
//! The grid owns one canonical set of millimetre heights. Every consumer
//! samples that set; changing query spacing cannot regenerate its landforms.

use crate::fixed::round_ratio;
use crate::HeightMm;
use thiserror::Error;

/// A physical position in absolute micrometres.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TerrainPoint {
    /// Eastward coordinate.
    pub x_um: i64,
    /// Southward coordinate.
    pub y_um: i64,
}

/// Where the fine terrain lattice sits in the world's cell frame
/// (`vocabulary.md` I1: cell `(gx, gy)` covers `[100·gx, 100·gx + 100)` m).
///
/// A stored cell's values are the fine field's point sample at lattice
/// position `(100·gx, 100·gy)` m (the generator's cell sampling), and I1
/// puts a cell's values at its centre `100·gx + 50`. So lattice position
/// `p` lies at world `p + FINE_FRAME_OFFSET_UM`: the lattice's node
/// `(0, 0)` is the centre of cell `(0, 0)`. Every consumer that reads the
/// fine field at world metres (the server's point and footprint queries,
/// tektomancer-refine's blocks) maps through [`TerrainPoint::fine_of_world`], so
/// the fine surface, the stored cells and the tactical blocks agree.
pub const FINE_FRAME_OFFSET_UM: i64 = 50_000_000;

impl TerrainPoint {
    /// The fine-lattice position of a world position (I1 cell frame).
    #[must_use]
    pub const fn fine_of_world(self) -> Self {
        Self {
            x_um: self.x_um.saturating_sub(FINE_FRAME_OFFSET_UM),
            y_um: self.y_um.saturating_sub(FINE_FRAME_OFFSET_UM),
        }
    }
}

/// Invalid grid geometry or sample storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum TerrainFieldError {
    /// Both axes require at least two lattice samples.
    #[error("terrain grid axes must each contain at least two samples")]
    InvalidDimensions,
    /// Adjacent samples must be separated by a positive distance.
    #[error("terrain grid spacing must be positive")]
    ZeroSpacing,
    /// The dimensions cannot be represented as an addressable sample count.
    #[error("terrain grid sample count exceeds addressable storage")]
    CapacityOverflow,
    /// The supplied height count differs from width times height.
    #[error("terrain grid height count does not match dimensions")]
    LengthMismatch,
    /// The last sample's absolute coordinate exceeds the signed domain.
    #[error("terrain grid extent overflows absolute coordinates")]
    ExtentOverflow,
}

/// Where a lattice lies: its first sample, its spacing and its sample
/// counts. Shared with the file codec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TerrainGeometry {
    pub(crate) origin: TerrainPoint,
    pub(crate) spacing_um: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// Cell and fractional micrometre coordinates for one in-domain query.
pub(crate) struct TerrainStencil {
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) fx: i128,
    pub(crate) fy: i128,
    pub(crate) spacing: i128,
}

impl TerrainGeometry {
    /// The sample count of valid dimensions whose last sample still has
    /// absolute coordinates.
    pub(crate) fn sample_count(&self) -> Result<usize, TerrainFieldError> {
        if self.width < 2 || self.height < 2 {
            return Err(TerrainFieldError::InvalidDimensions);
        }
        if self.spacing_um == 0 {
            return Err(TerrainFieldError::ZeroSpacing);
        }
        let count = usize::try_from(u64::from(self.width) * u64::from(self.height))
            .map_err(|_| TerrainFieldError::CapacityOverflow)?;
        count
            .checked_mul(std::mem::size_of::<HeightMm>())
            .ok_or(TerrainFieldError::CapacityOverflow)?;
        let last = |origin: i64, samples: u32| {
            i128::from(origin) + i128::from(samples - 1) * i128::from(self.spacing_um)
        };
        if last(self.origin.x_um, self.width) > i128::from(i64::MAX)
            || last(self.origin.y_um, self.height) > i128::from(i64::MAX)
        {
            return Err(TerrainFieldError::ExtentOverflow);
        }
        Ok(count)
    }

    /// The lattice cell around `point`, or `None` outside coverage. Both
    /// last lattice coordinates belong to the last cell.
    pub(crate) fn stencil(&self, point: TerrainPoint) -> Option<TerrainStencil> {
        let s = i128::from(self.spacing_um);
        let dx = i128::from(point.x_um) - i128::from(self.origin.x_um);
        let dy = i128::from(point.y_um) - i128::from(self.origin.y_um);
        let xmax = i128::from(self.width - 1) * s;
        let ymax = i128::from(self.height - 1) * s;
        if dx < 0 || dx > xmax || dy < 0 || dy > ymax {
            return None;
        }
        let x = (dx / s).min(i128::from(self.width - 2));
        let y = (dy / s).min(i128::from(self.height - 2));
        Some(TerrainStencil {
            x: u32::try_from(x).ok()?,
            y: u32::try_from(y).ok()?,
            fx: dx - x * s,
            fy: dy - y * s,
            spacing: s,
        })
    }
}

/// Owned lattice heights with closed first-to-last coverage on each axis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerrainField {
    geometry: TerrainGeometry,
    heights: Vec<HeightMm>,
}

pub(crate) fn interpolate_stencil(
    stencil: &TerrainStencil,
    corners: [HeightMm; 4],
) -> Option<HeightMm> {
    let s = stencil.spacing;
    let fx = stencil.fx;
    let fy = stencil.fy;
    let raw = corners.map(|h| i128::from(h.raw()));
    let numerator = raw[0] * (s - fx) * (s - fy)
        + raw[1] * fx * (s - fy)
        + raw[2] * (s - fx) * fy
        + raw[3] * fx * fy;
    let lo = raw.into_iter().min()?;
    let hi = raw.into_iter().max()?;
    i32::try_from(round_ratio(numerator, s * s).clamp(lo, hi))
        .ok()
        .map(HeightMm::new)
}

impl TerrainField {
    /// Validates and takes ownership of all lattice heights.
    ///
    /// `width` and `height` count samples, so the last coordinate is
    /// `origin + (count - 1) * spacing_um`.
    pub fn new(
        origin: TerrainPoint,
        spacing_um: u32,
        width: u32,
        height: u32,
        heights: Vec<HeightMm>,
    ) -> Result<Self, TerrainFieldError> {
        let geometry = TerrainGeometry {
            origin,
            spacing_um,
            width,
            height,
        };
        if heights.len() != geometry.sample_count()? {
            return Err(TerrainFieldError::LengthMismatch);
        }
        Ok(Self { geometry, heights })
    }

    /// First sample's absolute position.
    #[must_use]
    pub const fn origin(&self) -> TerrainPoint {
        self.geometry.origin
    }

    /// Distance between lattice samples, in micrometres.
    #[must_use]
    pub const fn spacing_um(&self) -> u32 {
        self.geometry.spacing_um
    }

    /// Number of samples along the eastward axis.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.geometry.width
    }

    /// Number of samples along the southward axis.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.geometry.height
    }

    /// Row-major owned heights, borrowed without mutable access.
    #[must_use]
    pub fn heights(&self) -> &[HeightMm] {
        &self.heights
    }

    /// Bilinearly interpolates the canonical samples, rounding once to the
    /// nearest millimetre with half-millimetre ties away from zero.
    ///
    /// Both last lattice coordinates are included. Outside coverage returns
    /// `None`; this method never wraps or clamps a query to the grid.
    #[must_use]
    pub fn sample(&self, point: TerrainPoint) -> Option<HeightMm> {
        let stencil = self.geometry.stencil(point)?;
        let x = usize::try_from(stencil.x).ok()?;
        let y = usize::try_from(stencil.y).ok()?;
        let width = usize::try_from(self.geometry.width).ok()?;
        let at = |ix: usize, iy: usize| -> Option<HeightMm> {
            self.heights
                .get(iy.checked_mul(width)?.checked_add(ix)?)
                .copied()
        };
        let corners = [at(x, y)?, at(x + 1, y)?, at(x, y + 1)?, at(x + 1, y + 1)?];
        interpolate_stencil(&stencil, corners)
    }
}
