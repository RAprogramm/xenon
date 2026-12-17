// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The search container: start, stop and the podman probes.

use tokio::process::Command;

use super::{
    paths::{SEARCH_CONTAINER, search_container_name, search_dir, searxng_image},
    settings::search_port_for
};
use crate::error::{AppError, AppResult};

/// Stop and remove the search container.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn stop_search_container() -> AppResult<()> {
    let output = std::process::Command::new("podman")
        .args(["stop", "-t", "5", SEARCH_CONTAINER])
        .output()?;

    if !output.status.success() && !podman_lacked_container(&output) {
        return Err(AppError::PodmanError {
            command: "podman stop".to_string(),
            message: String::from_utf8_lossy(&output.stderr).to_string()
        });
    }

    let output = std::process::Command::new("podman")
        .args(["rm", "-f", SEARCH_CONTAINER])
        .output()?;

    if !output.status.success() && !podman_lacked_container(&output) {
        return Err(AppError::PodmanError {
            command: "podman rm".to_string(),
            message: String::from_utf8_lossy(&output.stderr).to_string()
        });
    }

    Ok(())
}

/// Whether a podman failure only says the container does not exist.
///
/// Podman spells the answer in lower case, so the check ignores case.
fn podman_lacked_container(output: &std::process::Output) -> bool {
    String::from_utf8_lossy(&output.stderr)
        .to_lowercase()
        .contains("no such container")
}

/// Start search service.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn start_service(config: &crate::config::Config) -> AppResult<()> {
    let Some(container) = get_running_model_container().await? else {
        crate::cli::output::info(
            "Halogen Flash is not running. Run `xenon model use`, then `xenon search start`."
        );
        return Ok(());
    };

    if is_container_running(search_container_name()).await? {
        crate::cli::output::ok("The search service is running.");
        return Ok(());
    }

    let _ = stop_search_container().await;

    if !image_exists(searxng_image()).await? {
        crate::cli::output::info("Downloading the search service (~100 MB)...");
    }

    let port = search_port_for(config.server_port());
    let output = Command::new("podman")
        .args([
            "run",
            "-d",
            "--name",
            search_container_name(),
            "--network",
            &format!("container:{container}"),
            "-e",
            &format!("SEARXNG_PORT={port}"),
            "-e",
            "SEARXNG_BIND_ADDRESS=127.0.0.1",
            "-e",
            "FORCE_OWNERSHIP=false",
            "-v",
            &format!("{}:{}", search_dir().display(), "/etc/searxng:z"),
            searxng_image()
        ])
        .output()
        .await?;

    if !output.status.success() {
        return Err(AppError::PodmanError {
            command: "podman run".to_string(),
            message: String::from_utf8_lossy(&output.stderr).to_string()
        });
    }

    crate::cli::output::ok("The search service is running.");
    Ok(())
}

async fn get_running_model_container() -> AppResult<Option<String>> {
    let output = tokio::process::Command::new("podman")
        .args(["ps", "--format", "{{.Names}}"])
        .output()
        .await?;

    let names = String::from_utf8_lossy(&output.stdout);
    for name in names.lines() {
        if name.starts_with("halogen-") && name != SEARCH_CONTAINER {
            return Ok(Some(name.to_string()));
        }
    }
    Ok(None)
}

pub async fn is_container_running(name: &str) -> AppResult<bool> {
    let output = tokio::process::Command::new("podman")
        .args(["ps", "--format", "{{.Names}}"])
        .output()
        .await?;

    let names = String::from_utf8_lossy(&output.stdout);
    Ok(names.lines().any(|n| n == name))
}

pub async fn container_exists(name: &str) -> AppResult<bool> {
    let output = tokio::process::Command::new("podman")
        .args(["ps", "-a", "--format", "{{.Names}}"])
        .output()
        .await?;

    let names = String::from_utf8_lossy(&output.stdout);
    Ok(names.lines().any(|n| n == name))
}

async fn image_exists(image: &str) -> AppResult<bool> {
    let output = tokio::process::Command::new("podman")
        .args(["image", "exists", image])
        .output()
        .await?;
    Ok(output.status.success())
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_missing_container_reads_as_lacking_whatever_the_case() {
        let output = std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: Vec::new(),
            stderr: b"Error: no container with name or ID \"x\" found: no such container".to_vec()
        };
        assert!(super::podman_lacked_container(&output));

        let other = std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: Vec::new(),
            stderr: b"Error: permission denied".to_vec()
        };
        assert!(!super::podman_lacked_container(&other));
    }
}
