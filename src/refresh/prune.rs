// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Prune old image versions.

use crate::cli::output::{ask_yes_no, info, ok};
use crate::config::images::{image_unique_bytes, installed_versions};
use crate::error::AppResult;

/// Prompt to prune old image versions.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn prompt_prune_old_images(current_image: &str) -> AppResult<()> {
    let versions = installed_versions();
    if versions.len() <= 1 {
        return Ok(()); // Nothing to prune
    }

    let current_version = current_image.split(':').next_back().unwrap_or("");
    if !current_version
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_digit())
    {
        return Ok(()); // Can't determine current version
    }

    let older: Vec<_> = versions
        .iter()
        .filter(|v| crate::config::images::version_compare(v, current_version) < 0)
        .collect();

    if older.len() <= 1 {
        return Ok(()); // Only current + 1 older (fallback), nothing to prune
    }

    let to_prune = &older[1..]; // Skip index 0 (newest older)

    info("Older Halogen Flash images on disk:");
    for v in to_prune {
        let size = image_unique_bytes(v).unwrap_or(0);
        let size_gib = crate::weights::gibibytes(size);
        info(&format!("  v{v} — {size_gib} GiB"));
    }

    if ask_yes_no("Delete these older versions?", false)? {
        for v in to_prune {
            let image_ref = format!("ghcr.io/peonist-ai/halogen-flash-server:{v}");
            info(&format!("Removing v{v}..."));
            let status = tokio::process::Command::new("podman")
                .args(["rmi", &image_ref])
                .status()
                .await?;
            if status.success() {
                ok(&format!("Removed v{v}"));
            } else {
                eprintln!("Warning: failed to remove v{v}");
            }
        }
    }

    Ok(())
}
