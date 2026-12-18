// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The search container: start and stop.

use tokio::process::Command;

use super::{
    paths::{search_container_name, search_dir, searxng_image},
    settings::search_port_for,
};
use crate::{
    error::{AppError, AppResult},
    podman::{
        HFS_SEARCH_CONTAINER, container_running, container_states, running_engine_container,
    },
};

/// Stop and remove the search container.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn stop_search_container() -> AppResult<()> {
    let output = Command::new("podman")
        .args(["stop", "-t", "5", HFS_SEARCH_CONTAINER])
        .output()
        .await?;

    if !output.status.success() && !podman_lacked_container(&output) {
        return Err(AppError::PodmanError {
            command: "podman stop".to_string(),
            message: String::from_utf8_lossy(&output.stderr).to_string(),
        });
    }

    let output = Command::new("podman")
        .args(["rm", "-f", HFS_SEARCH_CONTAINER])
        .output()
        .await?;

    if !output.status.success() && !podman_lacked_container(&output) {
        return Err(AppError::PodmanError {
            command: "podman rm".to_string(),
            message: String::from_utf8_lossy(&output.stderr).to_string(),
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
    let Some(container) = get_running_model_container()? else {
        crate::cli::output::info(
            "Halogen Flash is not running. Run `xenon model use`, then `xenon search start`.",
        );
        return Ok(());
    };

    if container_running(search_container_name()) {
        crate::cli::output::ok("The search service is running.");
        return Ok(());
    }

    let _ = stop_search_container().await;

    if !crate::podman::image_exists_async(searxng_image()).await? {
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
            searxng_image(),
        ])
        .output()
        .await?;

    if !output.status.success() {
        return Err(AppError::PodmanError {
            command: "podman run".to_string(),
            message: String::from_utf8_lossy(&output.stderr).to_string(),
        });
    }

    crate::cli::output::ok("The search service is running.");
    Ok(())
}

/// The engine container the search service joins, when one runs.
fn get_running_model_container() -> AppResult<Option<String>> {
    Ok(running_engine_container(&container_states()?).map(std::string::ToString::to_string))
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_missing_container_reads_as_lacking_whatever_the_case() {
        let output = std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: Vec::new(),
            stderr: b"Error: no container with name or ID \"x\" found: no such container".to_vec(),
        };
        assert!(super::podman_lacked_container(&output));

        let other = std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: Vec::new(),
            stderr: b"Error: permission denied".to_vec(),
        };
        assert!(!super::podman_lacked_container(&other));
    }
}
