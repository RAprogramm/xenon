// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The images the containers pull from: the pull, the exists, and the
//! identity of an image already on disk.

use std::process::Command;

use crate::{
    cli::spinner::Spinner,
    error::{AppError, AppResult},
    podman::{podman_output, podman_output_async, stderr_detail}
};

/// Pull an image, keeping one line on the screen.
///
/// The pull is asked quietly: podman reports the layers one by one, and the
/// reader wants the fact that the image arrives, not the list of them. The
/// line the spinner keeps says what is pulled and for how long; a pull that
/// fails reports what podman said.
///
/// # Arguments
///
/// * `image` — the image reference to pull.
/// * `progress` — the line the screen keeps while the pull runs.
///
/// # Errors
///
/// Returns an error when podman cannot be spawned or the pull fails.
pub fn image_pull(image: &str, progress: &str) -> AppResult<()> {
    let spinner = Spinner::unbounded(progress);
    let output = Command::new("podman")
        .args(["pull", "--quiet", image])
        .output()
        .map_err(|e| AppError::PodmanError {
            command: format!("podman pull {image}"),
            message: e.to_string()
        })?;
    drop(spinner);
    if !output.status.success() {
        return Err(AppError::PodmanError {
            command: format!("podman pull {image}"),
            message: pull_failure(&output.stderr)
        });
    }
    tracing::info!(image = image, "the image pull finishes");
    Ok(())
}

/// What podman said when the pull failed.
fn pull_failure(stderr: &[u8]) -> String {
    let detail = stderr_detail(&String::from_utf8_lossy(stderr))
        .trim()
        .to_string();
    if detail.is_empty() {
        "the pull did not finish".to_string()
    } else {
        detail
    }
}

/// Pull an image without blocking the runtime.
///
/// # Arguments
///
/// * `image` — the image reference to pull.
/// * `progress` — the line the screen keeps while the pull runs.
///
/// # Errors
///
/// Returns an error when podman cannot be spawned or the pull fails.
pub async fn image_pull_async(image: &str, progress: &str) -> AppResult<()> {
    let image = image.to_string();
    let progress = progress.to_string();
    tokio::task::spawn_blocking(move || image_pull(&image, &progress))
        .await
        .map_err(|error| AppError::PodmanError {
            command: "podman pull".to_string(),
            message: format!("the pull cannot run: {error}")
        })?
}

/// Whether the image is on this machine.
///
/// # Errors
///
/// Returns an error when podman cannot be asked.
pub fn image_exists(image: &str) -> AppResult<bool> {
    Ok(podman_output(&["image", "exists", image])?.status.success())
}

/// Pull the image when it is not on the machine yet.
///
/// # Arguments
///
/// * `image` — the image to fetch.
/// * `progress` — the line shown before the pull starts.
///
/// # Errors
///
/// Returns an error when podman cannot be asked or the pull fails.
pub fn pull_image_if_missing(image: &str, progress: &str) -> AppResult<()> {
    if image_exists(image)? {
        return Ok(());
    }
    image_pull(image, progress)
}

/// Get the image digest for a local image.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn image_digest(image: &str) -> AppResult<Option<String>> {
    let output = podman_output(&["images", "--format", "{{.Digest}}", image])?;
    let digest = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if digest.is_empty() || digest == "<none>" {
        Ok(None)
    } else {
        Ok(Some(digest))
    }
}

/// Whether the image is on this machine, asked without blocking the runtime.
///
/// # Errors
///
/// Returns an error when podman cannot be asked.
pub async fn image_exists_async(image: &str) -> AppResult<bool> {
    Ok(podman_output_async(&["image", "exists", image])
        .await?
        .status
        .success())
}

/// Get the image ID for a local image.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn image_id(image: &str) -> AppResult<Option<String>> {
    let output = podman_output(&["images", "--format", "{{.ID}}", image])?;
    let id = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if id.is_empty() {
        Ok(None)
    } else {
        Ok(Some(id))
    }
}
