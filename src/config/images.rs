// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Container image reference handling and version resolution.

use std::process::Command;

use crate::error::{AppError, AppResult};

/// Halogen Flash image repository.
pub const HALOGEN_IMAGE_REPO: &str = "ghcr.io/peonist-ai/halogen-flash-server";

/// Recommended image (latest).
pub const HALOGEN_RECOMMENDED_IMAGE: &str = "ghcr.io/peonist-ai/halogen-flash-server:latest";

/// Normalize an image reference to a full reference.
#[must_use]
pub fn normalize_image(value: &str) -> String {
    if value.contains('/') {
        value.to_string()
    } else if value.starts_with(':') {
        format!("{HALOGEN_IMAGE_REPO}{value}")
    } else {
        format!("{HALOGEN_IMAGE_REPO}:{value}")
    }
}

/// Get the version from a local image's label.
///
/// # Arguments
///
/// * `image` — image reference to inspect.
///
/// # Returns
///
/// The version label of the local image.
///
/// # Errors
///
/// Returns an error when Podman cannot inspect the image or when the image
/// carries no version label.
pub fn image_version_local(image: &str) -> AppResult<String> {
    let output = Command::new("podman")
        .args([
            "image",
            "inspect",
            image,
            "--format",
            "{{ index .Config.Labels \"org.opencontainers.image.version\" }}"
        ])
        .output()?;

    if !output.status.success() {
        return Err(AppError::ImageNotFound {
            reference: image.to_string()
        });
    }

    let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !version.starts_with(|c: char| c.is_ascii_digit()) {
        return Err(AppError::VersionParseError {
            details: "No version label".to_string()
        });
    }

    Ok(version)
}

/// Get the version from an image reference (tag or local).
///
/// # Arguments
///
/// * `image` — image reference, with or without a version tag.
///
/// # Returns
///
/// The version of the image.
///
/// # Errors
///
/// Returns an error when the reference carries no numeric tag and the local
/// image cannot be inspected.
pub fn image_version(image: &str) -> AppResult<String> {
    let tag = image.split(':').next_back().unwrap_or("");
    if tag.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        Ok(tag.to_string())
    } else {
        image_version_local(image)
    }
}

/// Get the version from the registry (upstream).
///
/// # Arguments
///
/// * `_image` — image reference to query.
///
/// # Returns
///
/// The upstream version of the image.
///
/// # Errors
///
/// Always returns an error because the upstream version check is not
/// implemented.
pub fn image_version_upstream(_image: &str) -> AppResult<String> {
    Err(AppError::NetworkError {
        message: "Upstream version check not implemented".to_string()
    })
}

/// Resolve a moving tag (latest) to its concrete version.
///
/// The upstream lookup is not implemented; the tag is returned unchanged.
#[must_use]
pub fn resolve_moving_tag(image: &str) -> String {
    image.to_string()
}

/// Display an image reference with version if available.
#[must_use]
pub fn image_display(image: &str) -> String {
    let tag = image.split(':').next_back().unwrap_or("");
    if tag.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        image.to_string()
    } else {
        image_version_local(image)
            .map_or_else(|_| image.to_string(), |v| format!("{image} (v{v})"))
    }
}

/// Version label for display (prefixes with 'v' if numeric).
#[must_use]
pub fn version_label(image: &str) -> String {
    let tag = image.split(':').next_back().unwrap_or("");
    if tag.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("v{tag}")
    } else {
        tag.to_string()
    }
}

/// Check if image tag is >= minimum version.
///
/// A tag that carries no version, such as `latest` or a commit hash, counts as
/// capable: it names a release that is newer than the minimum.
#[must_use]
pub fn image_tag_ge(image: &str, min_version: &str) -> bool {
    let tag = image.split(':').next_back().unwrap_or("");
    if !tag.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return true;
    }
    version_compare(tag, min_version) >= 0
}

/// Compare two version strings.
///
/// # Arguments
///
/// * `a` — left version string.
/// * `b` — right version string.
///
/// # Returns
///
/// A negative number when `a` is older, zero when both versions match, and a
/// positive number when `a` is newer.
#[must_use]
pub fn version_compare(a: &str, b: &str) -> i32 {
    let a_parts: Vec<u32> = a.split('.').filter_map(|s| s.parse().ok()).collect();
    let b_parts: Vec<u32> = b.split('.').filter_map(|s| s.parse().ok()).collect();

    let max_len = a_parts.len().max(b_parts.len());
    for i in 0..max_len {
        let a_val = a_parts.get(i).copied().unwrap_or(0);
        let b_val = b_parts.get(i).copied().unwrap_or(0);
        if a_val != b_val {
            return a_val.cmp(&b_val) as i32;
        }
    }
    0
}

/// Get installed versions of Halogen Flash.
#[must_use]
pub fn installed_versions() -> Vec<String> {
    let output = Command::new("podman")
        .args(["images", "--format", "{{.Repository}}:{{.Tag}}"])
        .output();

    match output {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let mut versions = Vec::new();
            for line in stdout.lines() {
                if line.starts_with(&format!("{HALOGEN_IMAGE_REPO}:")) {
                    let tag = line.split(':').next_back().unwrap_or("");
                    if tag.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                        versions.push(tag.to_string());
                    }
                }
            }
            versions.sort_by(|a, b| version_compare(b, a).cmp(&0));
            versions
        }
        _ => Vec::new()
    }
}

/// Get unique size of an image version (space freed by deleting it).
///
/// # Arguments
///
/// * `version` — version tag of the image.
///
/// # Returns
///
/// The number of bytes the image occupies on its own.
///
/// # Errors
///
/// Returns an error when Podman cannot report the image size.
pub fn image_unique_bytes(version: &str) -> AppResult<u64> {
    let output = Command::new("podman")
        .args(["system", "df", "-v"])
        .output()?;

    if !output.status.success() {
        let output = Command::new("podman")
            .args([
                "image",
                "inspect",
                &format!("{HALOGEN_IMAGE_REPO}:{version}"),
                "--format",
                "{{.Size}}"
            ])
            .output()?;
        let size_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let size = size_str.parse().map_err(|_| AppError::ParseError {
            message: format!("podman image inspect size not an integer: {size_str}")
        })?;
        return Ok(size);
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 3
            && parts[0] == HALOGEN_IMAGE_REPO
            && parts[1] == version
            && let Some(size_str) = parts.get(parts.len() - 2)
        {
            return parse_human_size(size_str);
        }
    }

    let output = Command::new("podman")
        .args([
            "image",
            "inspect",
            &format!("{HALOGEN_IMAGE_REPO}:{version}"),
            "--format",
            "{{.Size}}"
        ])
        .output()?;
    let size = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .unwrap_or(0);
    Ok(size)
}

/// Size suffixes and their exact byte multipliers.
///
/// Binary units (GiB, MiB, KiB) use powers of 1024.
/// Decimal units (GB, MB, KB) use powers of 1000.
/// This matches podman's output format.
const SIZE_UNITS: [(&str, u64); 7] = [
    ("GiB", 1_073_741_824),
    ("MiB", 1_048_576),
    ("KiB", 1_024),
    ("GB", 1_000_000_000),
    ("MB", 1_000_000),
    ("KB", 1_000),
    ("B", 1)
];

fn parse_human_size(s: &str) -> AppResult<u64> {
    let s = s.trim();
    let (num_str, unit) = SIZE_UNITS
        .iter()
        .find_map(|(suffix, unit)| s.strip_suffix(*suffix).map(|num| (num, *unit)))
        .unwrap_or((s, 1));

    scale_decimal(num_str.trim(), unit, s)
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

/// Minimum image version for v2 support.
pub const V2_MIN_IMAGE: &str = "0.15.0";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_image() {
        assert_eq!(
            normalize_image("0.20.7"),
            "ghcr.io/peonist-ai/halogen-flash-server:0.20.7"
        );
        assert_eq!(
            normalize_image(":0.20.7"),
            "ghcr.io/peonist-ai/halogen-flash-server:0.20.7"
        );
        assert_eq!(
            normalize_image("ghcr.io/test:latest"),
            "ghcr.io/test:latest"
        );
    }

    #[test]
    fn test_version_compare() {
        assert_eq!(version_compare("0.20.7", "0.20.6"), 1);
        assert_eq!(version_compare("0.20.7", "0.20.7"), 0);
        assert_eq!(version_compare("0.20.6", "0.20.7"), -1);
        assert_eq!(version_compare("1.0.0", "0.99.99"), 1);
    }

    #[test]
    fn test_image_tag_ge() {
        assert!(image_tag_ge("ghcr.io/test:0.20.7", "0.20.0"));
        assert!(!image_tag_ge("ghcr.io/test:0.19.0", "0.20.0"));
        assert!(image_tag_ge("ghcr.io/test:latest", "0.20.0"));
    }

    #[test]
    fn test_version_label() {
        assert_eq!(version_label("ghcr.io/test:0.20.7"), "v0.20.7");
        assert_eq!(version_label("ghcr.io/test:latest"), "latest");
        assert_eq!(version_label("ghcr.io/test:sha256:abc"), "abc");
    }

    #[test]
    fn test_parse_human_size() {
        assert_eq!(parse_human_size("10GB").unwrap(), 10 * 1_000_000_000);
        assert_eq!(parse_human_size("500MB").unwrap(), 500 * 1_000_000);
        assert_eq!(parse_human_size("1GiB").unwrap(), 1024_u64.pow(3));
    }
}
