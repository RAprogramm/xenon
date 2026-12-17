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
    numeric_tag(image).map_or_else(|| image_version_local(image), |tag| Ok(tag.to_string()))
}

/// The tag of an image reference: the part after the last colon.
///
/// # Arguments
///
/// * `image` — image reference, with or without a tag.
fn tag_of(image: &str) -> &str {
    image.split(':').next_back().unwrap_or("")
}

/// The tag of an image reference when it names a version.
///
/// A tag that starts with a digit names a version; `latest` and a commit hash
/// name a release without saying which one.
///
/// # Arguments
///
/// * `image` — image reference, with or without a tag.
fn numeric_tag(image: &str) -> Option<&str> {
    let tag = tag_of(image);
    tag.starts_with(|c: char| c.is_ascii_digit()).then_some(tag)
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
    if numeric_tag(image).is_some() {
        image.to_string()
    } else {
        image_version_local(image)
            .map_or_else(|_| image.to_string(), |v| format!("{image} (v{v})"))
    }
}

/// Version label for display (prefixes with 'v' if numeric).
#[must_use]
pub fn version_label(image: &str) -> String {
    numeric_tag(image).map_or_else(|| tag_of(image).to_string(), |tag| format!("v{tag}"))
}

/// Check if image tag is >= minimum version.
///
/// A tag that carries no version, such as `latest` or a commit hash, counts as
/// capable: it names a release that is newer than the minimum.
#[must_use]
pub fn image_tag_ge(image: &str, min_version: &str) -> bool {
    let Some(tag) = numeric_tag(image) else {
        return true;
    };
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
                if line.starts_with(&format!("{HALOGEN_IMAGE_REPO}:"))
                    && let Some(tag) = numeric_tag(line)
                {
                    versions.push(tag.to_string());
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
        return inspect_size(version);
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 3
            && parts[0] == HALOGEN_IMAGE_REPO
            && parts[1] == version
            && let Some(size_str) = parts.get(parts.len() - 2)
        {
            return crate::size::parse_human_size(size_str);
        }
    }

    inspect_size(version)
}

/// The size `podman image inspect` reports for a local image.
///
/// # Arguments
///
/// * `version` — version tag of the image.
///
/// # Returns
///
/// The number of bytes the image carries.
///
/// # Errors
///
/// Returns an error when the inspected output is not an integer.
fn inspect_size(version: &str) -> AppResult<u64> {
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
    size_str.parse().map_err(|_| AppError::ParseError {
        message: format!("podman image inspect size not an integer: {size_str}")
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
    fn only_a_tag_starting_with_a_digit_names_a_version() {
        assert_eq!(numeric_tag("ghcr.io/test:0.20.7"), Some("0.20.7"));
        assert_eq!(numeric_tag("ghcr.io/test:latest"), None);
        assert_eq!(numeric_tag("ghcr.io/test:abc123"), None);
        assert_eq!(tag_of("ghcr.io/test:latest"), "latest");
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
        assert_eq!(
            crate::size::parse_human_size("10GB").unwrap(),
            10 * 1_000_000_000
        );
        assert_eq!(
            crate::size::parse_human_size("500MB").unwrap(),
            500 * 1_000_000
        );
        assert_eq!(
            crate::size::parse_human_size("1GiB").unwrap(),
            1024_u64.pow(3)
        );
    }

    #[test]
    fn podman_reports_sizes_with_a_lower_case_kilo_byte() {
        assert_eq!(crate::size::parse_human_size("27.87kB").unwrap(), 27_870);
        assert_eq!(
            crate::size::parse_human_size("2TB").unwrap(),
            2_000_000_000_000
        );
    }
}
