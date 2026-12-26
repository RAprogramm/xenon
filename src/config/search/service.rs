// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The search container: start and stop.

use std::time::Duration;

use super::{
    paths::{search_container_name, search_dir, searxng_image},
    settings::search_port_for
};
use crate::{
    cli::output::{info, ok},
    error::{AppError, AppResult},
    podman::{
        SEARCH_CONTAINER, container_running_async, container_states, image_exists_async,
        podman_output_async, running_engine_container
    }
};

/// Stop and remove the search container.
///
/// A search container left in `created` or `removing` state clears on a later
/// attempt, so a cleanup that lands during a state change retries itself.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn stop_search_container() -> AppResult<()> {
    let mut last_error = String::new();
    for attempt in 0..RUN_TRIES {
        let output = podman_output_async(&["stop", "-t", "5", SEARCH_CONTAINER]).await?;
        if !output.status.success() && !podman_lacked_container(&output) {
            last_error = String::from_utf8_lossy(&output.stderr).to_string();
            if !is_transition_error(&last_error) {
                return Err(AppError::PodmanError {
                    command: "podman stop".to_string(),
                    message: last_error
                });
            }
        }
        let output = podman_output_async(&["rm", "-f", SEARCH_CONTAINER]).await?;
        if output.status.success() || podman_lacked_container(&output) {
            return Ok(());
        }
        last_error = String::from_utf8_lossy(&output.stderr).to_string();
        if !is_transition_error(&last_error) {
            return Err(AppError::PodmanError {
                command: "podman rm".to_string(),
                message: last_error
            });
        }
        if attempt + 1 < RUN_TRIES {
            tokio::time::sleep(RUN_RETRY).await;
        }
    }
    Err(AppError::PodmanError {
        command: "podman rm".to_string(),
        message: last_error
    })
}

/// Whether a podman failure only says the container does not exist.
///
/// Podman spells the answer in lower case, so the check ignores case.
fn podman_lacked_container(output: &std::process::Output) -> bool {
    String::from_utf8_lossy(&output.stderr)
        .to_lowercase()
        .contains("no such container")
}

/// How many times a start or a cleanup is tried while a container changes
/// state.
const RUN_TRIES: usize = 3;

/// The pause before the next attempt to start or clean up the search service.
const RUN_RETRY: Duration = Duration::from_millis(250);

/// Start search service.
///
/// Podman shares the engine's network, so a search start that lands while the
/// engine is being removed fails with a libpod state error. Each failed start
/// clears the leftover search container and tries again while the engine still
/// runs, and ends quietly once the engine is gone.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn start_service(config: &crate::config::Config) -> AppResult<()> {
    let Some(container) = running_engine_container_name()? else {
        info("Halogen Flash is not running. Run `xenon model use`, then `xenon search start`.");
        return Ok(());
    };
    if container_running_async(search_container_name()).await? {
        ok("The search service is running.");
        return Ok(());
    }
    let _ = stop_search_container().await;
    if !image_exists_async(searxng_image()).await? {
        info("Downloading the search service (~100 MB)...");
    }
    let port = search_port_for(config.server_port())?;
    let args = [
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
    ];
    let mut last_error = String::new();
    for attempt in 0..RUN_TRIES {
        let output = podman_output_async(&args).await?;
        if output.status.success() {
            ok("The search service is running.");
            return Ok(());
        }
        last_error = String::from_utf8_lossy(&output.stderr).to_string();
        if !is_transition_error(&last_error) {
            break;
        }
        let _ = stop_search_container().await;
        if !container_running_async(&container).await? {
            info(
                "Halogen Flash is not running. Run `xenon model use`, then `xenon search start`."
            );
            return Ok(());
        }
        if attempt + 1 < RUN_TRIES {
            tokio::time::sleep(RUN_RETRY).await;
        }
    }
    Err(AppError::PodmanError {
        command: "podman run".to_string(),
        message: last_error
    })
}

/// Whether podman refused because a container is appearing or disappearing.
fn is_transition_error(stderr: &str) -> bool {
    let lower = stderr.to_lowercase();
    [
        "being removed",
        "container state improper",
        "starting some containers",
        "no such container",
        "name is already in use"
    ]
    .iter()
    .any(|phrase| lower.contains(phrase))
}

/// The engine container the search service joins, when one runs.
fn running_engine_container_name() -> AppResult<Option<String>> {
    Ok(running_engine_container(&container_states()?).map(std::string::ToString::to_string))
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

    #[test]
    fn a_removal_race_reads_as_transient() {
        let stderr = " \
            time=\"2026-12-25T15:46:59+07:00\" level=error msg=\"Starting some container dependencies\"\n\
            time=\"2026-12-25T15:46:59+07:00\" level=error msg=\"\\\"cannot start container 2a827 as it is being removed: container state improper\\\"\"\n\
            Error: starting some containers: internal libpod error";
        assert!(super::is_transition_error(stderr));
    }

    #[test]
    fn a_real_failure_is_not_a_transition() {
        assert!(!super::is_transition_error(
            "Error: no device /dev/accel/accel0"
        ));
    }
}
