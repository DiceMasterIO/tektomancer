//! Q-format fixed-point newtypes (`05-dependencies.md` §Q7).
//!
//! Sim-facing values are integers so the world is bit-identical across
//! platforms — `architecture-interview.md` §Q4 forbids float variance in
//! sim paths.

/// `numerator / denominator` to the nearest integer, halves away from zero:
/// the one rounding rule of interpolated heights. `denominator` is not zero.
#[inline]
#[must_use]
pub const fn round_ratio(numerator: i128, denominator: i128) -> i128 {
    let (n, d) = if denominator < 0 {
        (-numerator, -denominator)
    } else {
        (numerator, denominator)
    };
    if n < 0 {
        -((-n + d / 2) / d)
    } else {
        (n + d / 2) / d
    }
}

/// Elevation in millimetres above sea level; negative below.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct HeightMm(i32);

impl HeightMm {
    /// Sea level.
    pub const SEA_LEVEL: Self = Self(0);

    /// Wraps a raw millimetre count.
    #[must_use]
    pub const fn new(mm: i32) -> Self {
        Self(mm)
    }

    /// The raw millimetre count.
    #[must_use]
    pub const fn raw(self) -> i32 {
        self.0
    }
}

/// Temperature in hundredths of a degree Celsius.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct TempCentiC(i16);

impl TempCentiC {
    /// Wraps a raw hundredth-degree count.
    #[must_use]
    pub const fn new(centi: i16) -> Self {
        Self(centi)
    }

    /// The raw hundredth-degree count.
    #[must_use]
    pub const fn raw(self) -> i16 {
        self.0
    }
}

/// Annual rainfall in millimetres.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct RainfallMm(u16);

impl RainfallMm {
    /// Wraps a raw millimetre count.
    #[must_use]
    pub const fn new(mm: u16) -> Self {
        Self(mm)
    }

    /// The raw millimetre count.
    #[must_use]
    pub const fn raw(self) -> u16 {
        self.0
    }
}

/// River discharge in thousandths of a cubic metre per second.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct DischargeMilli(u64);

impl DischargeMilli {
    /// Wraps a raw thousandth-cumec count.
    #[must_use]
    pub const fn new(milli: u64) -> Self {
        Self(milli)
    }

    /// The raw thousandth-cumec count.
    #[must_use]
    pub const fn raw(self) -> u64 {
        self.0
    }
}
