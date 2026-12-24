// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Parsing human-readable sizes into bytes, and bytes back into the
//! gibibytes the user reads.

use crate::error::{AppError, AppResult};

/// Size suffixes and their exact byte multipliers.
///
/// Binary units (GiB, MiB, KiB) use powers of 1024.
/// Decimal units (GB, MB, TB, KB, kB) use powers of 1000; podman reports
/// image sizes with the lower-case `kB`. The single-letter units
/// (G, M, K) are the binary ones the downloader reports with.
const SIZE_UNITS: [(&str, u64); 12] = [
    ("GiB", 1_073_741_824),
    ("MiB", 1_048_576),
    ("KiB", 1_024),
    ("GB", 1_000_000_000),
    ("MB", 1_000_000),
    ("TB", 1_000_000_000_000),
    ("KB", 1_000),
    ("kB", 1_000),
    ("B", 1),
    ("G", 1_073_741_824),
    ("M", 1_048_576),
    ("K", 1_024)
];

/// The size in bytes of a human-readable size like `12.5 GiB`.
///
/// # Arguments
///
/// * `text` — the size as written, with or without a unit.
///
/// # Errors
///
/// Returns an error when the text is not a size.
pub fn parse_human_size(text: &str) -> AppResult<u64> {
    let text = text.trim();
    let (num_str, unit) = SIZE_UNITS
        .iter()
        .find_map(|(suffix, unit)| text.strip_suffix(*suffix).map(|num| (num, *unit)))
        .unwrap_or((text, 1));
    scale_decimal(num_str.trim(), unit, text)
}

/// The gibibytes a size covers, rounded down.
#[must_use]
pub const fn gibibytes(bytes: u64) -> u64 {
    const BYTES_IN_GIB: u64 = 1_073_741_824;
    bytes / BYTES_IN_GIB
}

/// The gibibytes of a size as a float, computed through two 32-bit halves
/// so every `u64` converts without loss.
#[must_use]
pub fn gibibytes_f64(bytes: u64) -> f64 {
    const BYTES_IN_GIB: f64 = 1_073_741_824.0;
    const TWO_POW_32: f64 = 4_294_967_296.0;
    let high = f64::from(u32::try_from(bytes >> 32).unwrap_or(u32::MAX)) * TWO_POW_32;
    let low = f64::from(u32::try_from(bytes & 0xffff_ffff).unwrap_or(u32::MAX));
    (high + low) / BYTES_IN_GIB
}

/// The size as the reader reads it: gibibytes when large, mebibytes when
/// middling, kibibytes when small.
#[must_use]
pub fn gib_of(bytes: u64) -> String {
    const GIB: u64 = 1_073_741_824;
    const MIB: u64 = 1_048_576;
    if bytes >= GIB {
        format!("{} GiB", gibibytes(bytes))
    } else if bytes >= MIB {
        format!("{} MiB", bytes / MIB)
    } else {
        format!("{} KiB", bytes / 1024)
    }
}

/// Scale a decimal number by a byte multiplier without losing precision.
///
/// The whole part and the fractional remainder are scaled separately, so no
/// floating-point rounding takes place.
fn scale_decimal(value: &str, unit: u64, original: &str) -> AppResult<u64> {
    let (whole_str, frac_str) = value.split_once('.').unwrap_or((value, ""));
    let whole: u64 = whole_str.parse().map_err(|_| AppError::ParseError {
        message: format!("Invalid size: {original}")
    })?;
    let whole_bytes = whole
        .checked_mul(unit)
        .ok_or_else(|| AppError::ParseError {
            message: format!("Size out of range: {original}")
        })?;
    if frac_str.is_empty() {
        return Ok(whole_bytes);
    }
    if !frac_str.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::ParseError {
            message: format!("Invalid size: {original}")
        });
    }
    let scale = u32::try_from(frac_str.len())
        .ok()
        .and_then(|digits| 10_u64.checked_pow(digits))
        .ok_or_else(|| AppError::ParseError {
            message: format!("Invalid size: {original}")
        })?;
    let fraction: u64 = frac_str.parse().map_err(|_| AppError::ParseError {
        message: format!("Invalid size: {original}")
    })?;
    let fraction_bytes = fraction
        .checked_mul(unit)
        .ok_or_else(|| AppError::ParseError {
            message: format!("Size out of range: {original}")
        })?
        / scale;
    whole_bytes
        .checked_add(fraction_bytes)
        .ok_or_else(|| AppError::ParseError {
            message: format!("Size out of range: {original}")
        })
}

#[cfg(test)]
mod tests {
    use super::parse_human_size;

    #[test]
    fn decimal_and_binary_gigabytes_stay_distinct() {
        assert_eq!(parse_human_size("1GB").expect("decimal"), 1_000_000_000);
        assert_eq!(parse_human_size("1GiB").expect("binary"), 1_073_741_824);
    }

    #[test]
    fn rejects_empty_and_junk_input() {
        assert!(parse_human_size("").is_err());
        assert!(parse_human_size("   ").is_err());
        assert!(parse_human_size("abc").is_err());
        assert!(parse_human_size("1.2.3GB").is_err());
        assert!(parse_human_size("NaNGB").is_err());
        assert!(parse_human_size("infMB").is_err());
    }

    #[test]
    fn rejects_negative_and_overflowing_sizes() {
        assert!(parse_human_size("-1GB").is_err());
        assert!(parse_human_size("99999999999999999999999999999TB").is_err());
    }

    #[test]
    fn keeps_zero_and_plain_bytes() {
        assert_eq!(parse_human_size("0").expect("zero"), 0);
        assert_eq!(parse_human_size("42B").expect("bytes"), 42);
        assert_eq!(parse_human_size("  7 KiB  ").expect("trimmed"), 7_168);
    }
}
