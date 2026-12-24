// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The images the containers pull from: the pull, the exists, and the
//! identity of an image already on disk.

use std::process::Command;

use crate::{
    cli::output::info,
    error::{AppError, AppResult},
    podman::{podman_output, podman_output_async}
};

/// Pull an image.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn image_pull(image: &str) -> AppResult<()> {
    let status = Command::new("podman")
        .args(["pull", image])
        .status()
        .map_err(|e| AppError::PodmanError {
            command: format!("podman pull {image}"),
            message: e.to_string()
        })?;
    if !status.success() {
        return Err(AppError::PodmanError {
            command: format!("podman pull {image}"),
            message: "pull failed".to_string()
        });
    }
    Ok(())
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
    info(progress);
    image_pull(image)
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
