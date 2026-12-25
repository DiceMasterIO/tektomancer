//! Deterministic, integer Fourier filtering of a supplied white field.
//!
//! This is a source filter, not a height generator or coast policy. Its FFT
//! divides by two at every butterfly in *both* directions; global min/max
//! mapping cancels the resulting positive common scale factor.

use tektomancer_core::fixed::round_ratio;
use thiserror::Error;

#[path = "spectral_tables.rs"]
pub(super) mod spectral_tables;
#[path = "spectral_white.rs"]
mod spectral_white;
pub use spectral_white::{white_noise, white_noise_world};
#[path = "spectral_scale.rs"]
mod spectral_scale;
pub use spectral_scale::{calibration, filter_relief, ReliefScale};

const Q60_I64: i64 = 1_i64 << 60;
const Q60: i128 = 1_i128 << 60;
const MAX_AXIS: usize = 32_768;

/// Invalid filter input, insufficient caller-admitted scratch, or arithmetic failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SpectralError {
    /// Both axes must be supported radix-two lengths.
    #[error("spectral axes must be powers of two between 2 and 32768")]
    InvalidDimensions,
    /// The white-field length does not equal width times height.
    #[error("spectral input length does not match dimensions")]
    LengthMismatch,
    /// A supplied white sample is outside the fixed-point unit interval.
    #[error("spectral Q60 white sample lies outside [-1, 1]")]
    InvalidNoiseRange,
    /// Output height bounds must be strictly increasing.
    #[error("spectral output height range must be increasing")]
    InvalidHeightRange,
    /// Relief calibration requires a positive, representable millimetre span.
    #[error("spectral relief scale is invalid")]
    InvalidReliefScale,
    /// A precomputed Q16 macro-relief gate exceeded its full-scale value.
    #[error("spectral relief gate is outside Q16 bounds")]
    InvalidReliefGate,
    /// The supplied field has no non-DC relief after filtering.
    #[error("spectral field has no relief")]
    NoRelief,
    /// A checked size or fixed-point operation exceeded its representation.
    #[error("spectral arithmetic overflow")]
    ArithmeticOverflow,
    /// Working storage exceeds the caller's budget or cannot be reserved.
    #[error("spectral scratch budget exceeded")]
    ResourceLimit,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Complex {
    re: i64,
    im: i64,
}

/// Checks supported FFT axes and their addressable product.
pub(super) fn validated_shape(width: usize, height: usize) -> Result<usize, SpectralError> {
    if !(2..=MAX_AXIS).contains(&width)
        || !(2..=MAX_AXIS).contains(&height)
        || !width.is_power_of_two()
        || !height.is_power_of_two()
    {
        return Err(SpectralError::InvalidDimensions);
    }
    width
        .checked_mul(height)
        .ok_or(SpectralError::ArithmeticOverflow)
}

/// Checks that `input` covers supported axes exactly, and returns its length.
fn white_count(input: &[i64], width: usize, height: usize) -> Result<usize, SpectralError> {
    let count = validated_shape(width, height)?;
    if input.len() != count {
        return Err(SpectralError::LengthMismatch);
    }
    Ok(count)
}

fn narrow(value: i128) -> Result<i64, SpectralError> {
    i64::try_from(value).map_err(|_| SpectralError::ArithmeticOverflow)
}

fn multiply(a: Complex, b: Complex) -> Result<Complex, SpectralError> {
    let real = i128::from(a.re) * i128::from(b.re) - i128::from(a.im) * i128::from(b.im);
    let imag = i128::from(a.re) * i128::from(b.im) + i128::from(a.im) * i128::from(b.re);
    Ok(Complex {
        re: narrow(round_ratio(real, Q60))?,
        im: narrow(round_ratio(imag, Q60))?,
    })
}

fn fft(values: &mut [Complex], inverse: bool) -> Result<(), SpectralError> {
    let n = values.len();
    if n < 2 || !n.is_power_of_two() || n > MAX_AXIS {
        return Err(SpectralError::InvalidDimensions);
    }
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            values.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let table_index = usize::try_from(len.trailing_zeros())
            .map_err(|_| SpectralError::ArithmeticOverflow)?
            - 1;
        let (root_re, root_im) = spectral_tables::ROOTS_Q60[table_index];
        let root = Complex {
            re: root_re,
            im: if inverse { -root_im } else { root_im },
        };
        for start in (0..n).step_by(len) {
            let mut factor = Complex { re: Q60_I64, im: 0 };
            for offset in 0..len / 2 {
                let a = values[start + offset];
                let b = multiply(factor, values[start + offset + len / 2])?;
                values[start + offset] = Complex {
                    re: narrow(round_ratio(i128::from(a.re) + i128::from(b.re), 2))?,
                    im: narrow(round_ratio(i128::from(a.im) + i128::from(b.im), 2))?,
                };
                values[start + offset + len / 2] = Complex {
                    re: narrow(round_ratio(i128::from(a.re) - i128::from(b.re), 2))?,
                    im: narrow(round_ratio(i128::from(a.im) - i128::from(b.im), 2))?,
                };
                factor = multiply(factor, root)?;
            }
        }
        len *= 2;
    }
    Ok(())
}

fn transform_2d(
    field: &mut [Complex],
    width: usize,
    height: usize,
    column: &mut Vec<Complex>,
    inverse: bool,
) -> Result<(), SpectralError> {
    for row in field.chunks_exact_mut(width) {
        fft(row, inverse)?;
    }
    for x in 0..width {
        column.clear();
        for y in 0..height {
            column.push(field[y * width + x]);
        }
        fft(column, inverse)?;
        for y in 0..height {
            field[y * width + x] = column[y];
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formation::tests::case;

    #[test]
    fn filtered_reliefs_are_pinned() {
        let q = Q60_I64;
        let mode: Vec<i64> = (0..8).flat_map(|_| [q, 0, -q, 0, q, 0, -q, 0]).collect();
        let scale = calibration(&mode, 8, 3_000, 10_000).unwrap();
        let relief = |input: &[i64], w, h| filter_relief(input, w, h, &scale, 10_000).unwrap();
        let mut impulse = [0; 64];
        impulse[4 * 8 + 4] = q;
        let out = relief(&impulse, 8, 8);
        // The filter is periodic and reflection symmetric.
        for (x, y) in (0..8).flat_map(|y| (0..8).map(move |x| (x, y))) {
            let h = out[y * 8 + x].raw();
            assert!((h - out[y * 8 + (8 - x) % 8].raw()).abs() <= 1);
            assert!((h - out[(8 - y) % 8 * 8 + x].raw()).abs() <= 1);
        }
        // Equal physical frequencies weigh the same on a rectangle.
        let wave = [1_i64, 0, -1, 0];
        let cross: Vec<i64> = (0..4)
            .flat_map(|y| (0..8).map(move |x| q / 2 * (wave[x % 4] + wave[y])))
            .collect();
        let rect = relief(&cross, 8, 4);
        assert!((rect[1].raw() - rect[8].raw()).abs() <= 1);
        let white = white_noise(42, 16, 8, 10_000).unwrap();
        let square = white_noise(42, 8, 8, 512).unwrap();
        let from_white = calibration(&square, 8, 3_000, 10_000).unwrap();
        crate::golden::check(
            "spectral",
            [
                case("scale", &from_white),
                case("mode", &relief(&mode, 8, 8)),
                case("impulse", &out),
                case("rectangle", &rect),
                case("white", &relief(&white, 16, 8)),
            ],
        );
    }

    #[test]
    fn bad_filter_input_is_refused() {
        use SpectralError::{
            InvalidDimensions, InvalidNoiseRange, InvalidReliefScale, LengthMismatch, NoRelief,
            ResourceLimit,
        };
        let white = white_noise(42, 8, 8, 512).unwrap();
        let q = Q60_I64;
        for (input, side, span, budget, want) in [
            (&white[..9], 3, 3_000, 10_000, InvalidDimensions),
            (&white[..2], 2, 3_000, 10_000, LengthMismatch),
            (&[0; 4][..], 2, 3_000, 10_000, NoRelief),
            (&[q / 3; 4][..], 2, 3_000, 10_000, NoRelief),
            (
                &[i64::MIN, 0, 0, 0][..],
                2,
                3_000,
                10_000,
                InvalidNoiseRange,
            ),
            (&[q + 1, 0, 0, 0][..], 2, 3_000, 10_000, InvalidNoiseRange),
            (&white[..], 8, 0, 10_000, InvalidReliefScale),
            (&white[..], 8, u32::MAX, 10_000, InvalidReliefScale),
            (&white[..], 8, 3_000, 1, ResourceLimit),
        ] {
            assert_eq!(calibration(input, side, span, budget), Err(want));
        }
        let scale = calibration(&white, 8, 3_000, 10_000).unwrap();
        let filter = |input: &[i64], budget| filter_relief(input, 8, 8, &scale, budget);
        assert_eq!(filter(&[i64::MIN; 64], 10_000), Err(InvalidNoiseRange));
        assert_eq!(filter(&[0; 64], 1), Err(ResourceLimit));
        let flat = filter(&[0; 64], 10_000).unwrap();
        assert!(flat
            .iter()
            .all(|&h| h == tektomancer_core::HeightMm::SEA_LEVEL));
    }
}
