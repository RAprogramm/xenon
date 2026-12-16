// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Image pull and version resolution.

use crate::error::{AppError, AppResult};

/// Pull the image.
///
/// A pinned tag with a numeric version is skipped when the image is on disk
/// already: a pinned tag never changes under its name. A moving tag, such as
/// `latest`, pulls every time — podman checks the remote manifest and stops
/// on its own when the layers are the ones on disk.
///
/// # Arguments
///
/// * `image` — the image reference to pull.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn pull_image(image: &str) -> AppResult<()> {
    use crate::cli::output::{info, ok};

    let tag = image.split(':').next_back().unwrap_or("");
    let pinned = tag.chars().next().is_some_and(|c| c.is_ascii_digit());
    if pinned && image_exists(image).await? {
        ok(&format!("Halogen Flash {tag} is already on disk."));
        return Ok(());
    }

    info(&format!("Downloading Halogen Flash {tag}..."));
    let status = tokio::process::Command::new("podman")
        .args(["pull", image])
        .status()
        .await?;

    if !status.success() {
        return Err(AppError::PodmanError {
            command: "podman pull".to_string(),
            message: "the Halogen Flash download did not finish".to_string(),
        });
    }

    ok(&format!("Halogen Flash {tag} is on disk."));
    Ok(())
}

/// Check if image exists locally.
async fn image_exists(image: &str) -> AppResult<bool> {
    let output = tokio::process::Command::new("podman")
        .args(["image", "exists", image])
        .output()
        .await?;

    Ok(output.status.success())
}

/// Get local image version.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn image_version_local(image: &str) -> AppResult<Option<String>> {
    let output = tokio::process::Command::new("podman")
        .args([
            "image",
            "inspect",
            image,
            "--format",
            "{{ index .Config.Labels \"org.opencontainers.image.version\" }}",
        ])
        .output()
        .await?;

    if !output.status.success() {
        return Ok(None);
    }

    let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !version.starts_with(|character: char| character.is_ascii_digit()) {
        return Ok(None);
    }

    Ok(Some(version))
}
