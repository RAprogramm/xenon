// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Taking containers down: stop them, remove them, and clear the containers
//! that borrow a network before the one that holds it. Every stop and
//! removal runs inside a span carrying the container it works on, so the
//! journal records the start and the end of each teardown step.

use super::invoke::{podman_output, podman_stdout};
use crate::error::{AppError, AppResult};

/// Stop a container with a timeout.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[tracing::instrument(skip_all, fields(container = name, grace = timeout))]
pub fn container_stop(name: &str, timeout: u32) -> AppResult<()> {
    let output = podman_output(&["stop", "-t", &timeout.to_string(), name])?;
    if !output.status.success() {
        return Err(AppError::PodmanError {
            command: format!("podman stop -t {timeout} {name}"),
            message: String::from_utf8_lossy(&output.stderr).to_string()
        });
    }
    tracing::info!(container = name, grace = timeout, "the container stops");
    Ok(())
}

/// Stop and remove a container (cleanup).
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn container_stop_and_rm(name: &str, timeout: u32) -> AppResult<()> {
    let _ = container_stop(name, timeout);
    container_rm(name)
}

/// Remove a container forcefully, clearing the containers that borrow its
/// network first.
///
/// Podman refuses to remove a container while another one borrows its
/// network namespace, and a power-off with the server up leaves that pair
/// behind: the engine and the search sidecar both sit in `exited`. The
/// borrowers go first, then the container itself.
///
/// # Errors
///
/// Returns an error when the removal fails even after the borrowers are
/// gone.
#[tracing::instrument(skip_all, fields(container = name))]
pub fn container_rm(name: &str) -> AppResult<()> {
    let refused = podman_output(&["rm", "-f", name])?;
    if refused.status.success() {
        tracing::info!(container = name, "the container is removed");
        return Ok(());
    }
    remove_network_dependents(name);
    let retried = podman_output(&["rm", "-f", name])?;
    if retried.status.success() {
        tracing::info!(container = name, "the container is removed");
        return Ok(());
    }
    Err(AppError::PodmanError {
        command: format!("podman rm -f {name}"),
        message: String::from_utf8_lossy(&retried.stderr).to_string()
    })
}

/// Remove every container that borrows the network of `name`.
///
/// Each borrower leaves through [`container_rm`], so a chain of borrows
/// unwinds one level at a time.
pub fn remove_network_dependents(name: &str) {
    for dependent in network_dependents(name).unwrap_or_default() {
        let _ = container_stop(&dependent, 5);
        let _ = container_rm(&dependent);
    }
}

/// The names of the containers that borrow the network of `name`.
///
/// A container started with a network mode of `container:<id>` shares the
/// namespace of `<id>`, and podman refuses to remove that target while the
/// borrower exists. One listing over every container answers, so the check
/// costs two podman calls.
///
/// # Errors
///
/// Returns an error when podman cannot be asked.
pub fn network_dependents(name: &str) -> AppResult<Vec<String>> {
    let ids = podman_stdout(&["ps", "-a", "-q"])?;
    let listed: Vec<&str> = ids
        .lines()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .collect();
    if listed.is_empty() {
        return Ok(Vec::new());
    }
    let mut arguments: Vec<&str> = vec![
        "inspect",
        "--format",
        "{{.Name}}|{{.Id}}|{{.HostConfig.NetworkMode}}",
    ];
    arguments.extend(listed);
    let listing = podman_stdout(&arguments)?;
    let rows: Vec<(&str, &str, &str)> = listing
        .lines()
        .filter_map(|line| {
            let (row_name, rest) = line.split_once('|')?;
            let (id, mode) = rest.split_once('|')?;
            Some((row_name, id, mode))
        })
        .collect();
    let Some(target_id) = rows
        .iter()
        .find(|(row_name, _, _)| *row_name == name)
        .map(|(_, id, _)| *id)
    else {
        return Ok(Vec::new());
    };
    let borrowed = format!("container:{target_id}");
    Ok(rows
        .into_iter()
        .filter(|(row_name, _, mode)| *row_name != name && *mode == borrowed)
        .map(|(row_name, _, _)| row_name.to_string())
        .collect())
}
