//! Fixed-gain, physically band-limited relief from one reference calibration.

use super::{narrow, transform_2d, white_count, Complex, SpectralError, Q60_I64};
use tektomancer_core::fixed::round_ratio;
use tektomancer_core::HeightMm;

/// Immutable gain calibrated from one square reference field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReliefScale {
    reference_period_samples: u32,
    span_mm: u32,
    calibration_raw_range: i128,
}

fn admitted_count(
    input: &[i64],
    width: usize,
    height: usize,
    max_scratch_bytes: u64,
) -> Result<usize, SpectralError> {
    let count = white_count(input, width, height)?;
    if input
        .iter()
        .any(|&sample| sample.unsigned_abs() > Q60_I64.unsigned_abs())
    {
        return Err(SpectralError::InvalidNoiseRange);
    }
    let grid = count
        .checked_mul(std::mem::size_of::<Complex>() + std::mem::size_of::<HeightMm>())
        .ok_or(SpectralError::ArithmeticOverflow)?;
    let column = height
        .checked_mul(std::mem::size_of::<Complex>())
        .ok_or(SpectralError::ArithmeticOverflow)?;
    let peak = grid
        .checked_add(column)
        .ok_or(SpectralError::ArithmeticOverflow)?;
    if u64::try_from(peak).map_err(|_| SpectralError::ArithmeticOverflow)? > max_scratch_bytes {
        return Err(SpectralError::ResourceLimit);
    }
    Ok(count)
}

fn banded_coefficient(
    coefficient: Complex,
    k_squared: i128,
    long: usize,
    period: u32,
) -> Result<Complex, SpectralError> {
    if k_squared == 0 {
        return Ok(Complex::default());
    }
    let long_squared = i128::try_from(long)
        .map_err(|_| SpectralError::ArithmeticOverflow)?
        .pow(2);
    let period_squared = i128::from(period).pow(2);
    let denominator = k_squared
        .checked_mul(period_squared)
        .ok_or(SpectralError::ArithmeticOverflow)?;
    if denominator < long_squared {
        return Ok(Complex::default());
    }
    Ok(Complex {
        re: narrow(round_ratio(
            i128::from(coefficient.re) * long_squared,
            denominator,
        ))?,
        im: narrow(round_ratio(
            i128::from(coefficient.im) * long_squared,
            denominator,
        ))?,
    })
}

/// The white field filtered by `1/|frequency|²` with the DC term removed,
/// and with a `period` also without the modes of longer wavelength. The
/// result still carries the FFT's division by the cell count.
pub(super) fn filtered_field(
    input: &[i64],
    width: usize,
    height: usize,
    period: Option<u32>,
    max_scratch_bytes: u64,
) -> Result<Vec<Complex>, SpectralError> {
    let count = admitted_count(input, width, height, max_scratch_bytes)?;
    let mut field = Vec::new();
    field
        .try_reserve_exact(count)
        .map_err(|_| SpectralError::ResourceLimit)?;
    field.extend(input.iter().copied().map(|re| Complex { re, im: 0 }));
    let mut column = Vec::new();
    column
        .try_reserve_exact(height)
        .map_err(|_| SpectralError::ResourceLimit)?;
    transform_2d(&mut field, width, height, &mut column, false)?;

    let long = width.max(height);
    let xscale = long / width;
    let yscale = long / height;
    for y in 0..height {
        let ky = y.min(height - y) * yscale;
        for x in 0..width {
            let at = y * width + x;
            if x == 0 && y == 0 {
                field[at] = Complex::default();
                continue;
            }
            let kx = x.min(width - x) * xscale;
            let denominator =
                i128::try_from(kx * kx + ky * ky).map_err(|_| SpectralError::ArithmeticOverflow)?;
            if let Some(p) = period {
                field[at] = banded_coefficient(field[at], denominator, long, p)?;
            } else {
                field[at].re = narrow(round_ratio(i128::from(field[at].re), denominator))?;
                field[at].im = narrow(round_ratio(i128::from(field[at].im), denominator))?;
            }
        }
    }
    transform_2d(&mut field, width, height, &mut column, true)?;
    Ok(field)
}

/// Lowest and highest real value of a filtered field that has relief.
pub(super) fn raw_range(field: &[Complex]) -> Result<(i64, i64), SpectralError> {
    let values = || field.iter().map(|c| c.re);
    match (values().min(), values().max()) {
        (Some(lo), Some(hi)) if lo < hi => Ok((lo, hi)),
        _ => Err(SpectralError::NoRelief),
    }
}

/// Calibrates a fixed relief scale from a square reference white field.
///
/// The reference uses the legacy inverse-square filter without a wavelength
/// cutoff. Its FFT output has been divided by the square's cell count, so
/// the stored raw range multiplies by that count before height conversion.
pub fn calibration(
    input: &[i64],
    side: usize,
    span_mm: u32,
    max_scratch_bytes: u64,
) -> Result<ReliefScale, SpectralError> {
    if span_mm == 0 || span_mm > i32::MAX.unsigned_abs() {
        return Err(SpectralError::InvalidReliefScale);
    }
    let period = u32::try_from(side).map_err(|_| SpectralError::InvalidDimensions)?;
    let field = filtered_field(input, side, side, None, max_scratch_bytes)?;
    let (lo, hi) = raw_range(&field)?;
    let count = i128::try_from(field.len()).map_err(|_| SpectralError::ArithmeticOverflow)?;
    let raw_range = (i128::from(hi) - i128::from(lo))
        .checked_mul(count)
        .ok_or(SpectralError::ArithmeticOverflow)?;
    Ok(ReliefScale {
        reference_period_samples: period,
        span_mm,
        calibration_raw_range: raw_range,
    })
}

/// Filters one whole white field to signed, zero-DC millimetre relief.
///
/// Modes with wavelength longer than `scale.reference_period_samples()` at
/// equal X/Y sample spacing are removed. Remaining coefficients receive the
/// inverse-square physical gain without per-field min/max normalization.
pub fn filter_relief(
    input: &[i64],
    width: usize,
    height: usize,
    scale: &ReliefScale,
    max_scratch_bytes: u64,
) -> Result<Vec<HeightMm>, SpectralError> {
    let field = filtered_field(
        input,
        width,
        height,
        Some(scale.reference_period_samples),
        max_scratch_bytes,
    )?;
    let count = i128::try_from(field.len()).map_err(|_| SpectralError::ArithmeticOverflow)?;
    let mut out = Vec::new();
    out.try_reserve_exact(field.len())
        .map_err(|_| SpectralError::ResourceLimit)?;
    for c in field {
        let numerator = i128::from(c.re)
            .checked_mul(count)
            .and_then(|n| n.checked_mul(i128::from(scale.span_mm)))
            .ok_or(SpectralError::ArithmeticOverflow)?;
        let offset = round_ratio(numerator, scale.calibration_raw_range);
        out.push(HeightMm::new(
            i32::try_from(offset).map_err(|_| SpectralError::ArithmeticOverflow)?,
        ));
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waves_longer_than_the_reference_are_removed() {
        let c = Complex { re: Q60_I64, im: 0 };
        assert_eq!(banded_coefficient(c, 1, 16, 8), Ok(Complex::default()));
        assert_ne!(banded_coefficient(c, 4, 16, 8), Ok(Complex::default()));
    }
}
