// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The image pull.

use crate::{
    config::images::tag_of,
    error::{AppError, AppResult},
    podman::image_exists_async
};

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
    let tag = tag_of(image);
    let pinned = tag.chars().next().is_some_and(|c| c.is_ascii_digit());
    if pinned && image_exists_async(image).await? {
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
            message: "the Halogen Flash download did not finish".to_string()
        });
    }
    ok(&format!("Halogen Flash {tag} is on disk."));
    Ok(())
}
