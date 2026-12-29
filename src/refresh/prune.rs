// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Prune old image versions.

use crate::{
    cli::output::{ask_yes_no, can_ask, info, ok, warn},
    config::images::{
        HALOGEN_IMAGE_REPO, image_unique_bytes, installed_versions, tag_of, version_compare
    },
    error::AppResult,
    podman::podman_status_async,
    weights::gibibytes_f64
};

/// Prompt to prune old image versions.
///
/// # Arguments
///
/// * `current_image` — the image the upgrade moves to.
/// * `yes` — apply without the questions; the pruning declines on its own.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn prompt_prune_old_images(current_image: &str, yes: bool) -> AppResult<()> {
    let versions = installed_versions();
    if versions.len() <= 1 {
        return Ok(());
    }
    let current_version = tag_of(current_image);
    if !current_version
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_digit())
    {
        return Ok(());
    }
    let older: Vec<_> = versions
        .iter()
        .filter(|v| version_compare(v, current_version).is_lt())
        .collect();
    if older.len() <= 1 {
        return Ok(());
    }
    let to_prune = &older[1..];
    info("Older Halogen Flash versions on disk:");
    for v in to_prune {
        let size = image_unique_bytes(v).unwrap_or(0);
        let size_gib = gibibytes_f64(size);
        info(&format!("  Halogen Flash v{v} — {size_gib} GiB"));
    }
    if yes {
        warn("--yes declines the question, so the older versions stay on disk.");
        warn("Run `xenon upgrade` in a terminal to answer the question and prune them.");
        return Ok(());
    }
    if !can_ask() {
        warn("No one can answer here, so the older versions stay on disk.");
        warn("Run `xenon upgrade` in a terminal to answer the question and prune them.");
        return Ok(());
    }
    if ask_yes_no("Delete these older versions?", false)? {
        for v in to_prune {
            let image_ref = format!("{HALOGEN_IMAGE_REPO}:{v}");
            info(&format!("Removing Halogen Flash v{v}..."));
            if podman_status_async(&["rmi", image_ref.as_str()]).await? {
                ok(&format!("Removed Halogen Flash v{v}."));
            } else {
                warn(&format!("Halogen Flash v{v} stayed on the disk."));
            }
        }
    }
    Ok(())
}
