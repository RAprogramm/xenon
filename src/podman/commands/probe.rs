// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! What the containers on this machine are: which run, which exist, what they
//! mount and what they carry.

use super::invoke::{podman_output, podman_output_async, podman_stdout};
use crate::error::AppResult;

/// Check if a container is running, or why podman could not say.
///
/// Podman lists a container in `removing` state in `ps`, so the state field
/// decides; a container on its way out is not available to other containers.
///
/// # Errors
///
/// Returns an error when podman cannot be asked.
pub fn container_running_checked(name: &str) -> AppResult<bool> {
    let rows = podman_stdout(&["ps", "--format", "{{.Names}}|{{.State}}"])?;
    Ok(running_holds(rows.as_bytes(), name))
}

/// Check if a container is running.
#[must_use]
pub fn container_running(name: &str) -> bool {
    container_running_checked(name).unwrap_or(false)
}

/// Check if a container exists (any state).
#[must_use]
pub fn container_exists(name: &str) -> bool {
    podman_stdout(&["ps", "-a", "--format", "{{.Names}}"])
        .is_ok_and(|names| names_hold(names.as_bytes(), name))
}

/// The containers on this machine, each with its name and whether it runs.
///
/// One `ps -a` call answers both questions, so a report costs a single
/// probe.
///
/// # Errors
///
/// Returns an error when podman cannot be asked.
pub fn container_states() -> AppResult<Vec<(String, bool)>> {
    let stdout = podman_stdout(&["ps", "-a", "--format", "{{.Names}}|{{.State}}"])?;
    Ok(stdout
        .lines()
        .filter_map(|line| {
            let (name, state) = line.split_once('|')?;
            Some((name.to_string(), is_running_state(state)))
        })
        .collect())
}

/// Whether the named container runs, asked without blocking the runtime.
///
/// A container in `removing` state is not running, even though podman still
/// lists it in `ps`.
///
/// # Arguments
///
/// * `name` — the name of the container.
///
/// # Returns
///
/// `true` when the container runs.
///
/// # Errors
///
/// Returns an error when podman cannot be asked.
pub async fn container_running_async(name: &str) -> AppResult<bool> {
    let output = podman_output_async(&["ps", "--format", "{{.Names}}|{{.State}}"]).await?;
    Ok(running_holds(&output.stdout, name))
}

/// Whether the named container exists in any state, without blocking.
///
/// # Arguments
///
/// * `name` — the name of the container.
///
/// # Returns
///
/// `true` when the container exists.
///
/// # Errors
///
/// Returns an error when podman cannot be asked.
pub async fn container_exists_async(name: &str) -> AppResult<bool> {
    let output = podman_output_async(&["ps", "-a", "--format", "{{.Names}}"]).await?;
    Ok(names_hold(&output.stdout, name))
}

/// Whether the podman answer lists the name.
pub fn names_hold(stdout: &[u8], name: &str) -> bool {
    String::from_utf8_lossy(stdout)
        .split_whitespace()
        .any(|line| line == name)
}

/// Whether the state podman printed is `running`.
fn is_running_state(state: &str) -> bool {
    state.trim().eq_ignore_ascii_case("running")
}

/// Whether the podman listing marks the whole name as running.
pub fn running_holds(stdout: &[u8], name: &str) -> bool {
    String::from_utf8_lossy(stdout)
        .lines()
        .filter_map(|line| line.split_once('|'))
        .any(|(listed, state)| listed == name && is_running_state(state))
}

/// Get container environment variables.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn container_env(name: &str) -> AppResult<Vec<String>> {
    let output = podman_output(&[
        "inspect",
        name,
        "--format",
        "{{range .Config.Env}}{{println .}}{{end}}"
    ])?;
    if !output.status.success() {
        return Ok(Vec::new());
    }
    let env = String::from_utf8_lossy(&output.stdout);
    Ok(env.lines().map(std::string::ToString::to_string).collect())
}

/// The host folder a running container mounts at a target, when it does.
///
/// The mount source is the machine's own answer about what a container
/// serves: two models can share a checkpoint name, but only one folder can
/// sit at the same mount target.
#[must_use]
pub fn container_mount_source(name: &str, target: &str) -> Option<String> {
    let output = podman_output(&[
        "inspect",
        name,
        "--format",
        "{{range .Mounts}}{{.Source}}\t{{.Destination}}{{println}}{{end}}"
    ])
    .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .find(|(_, destination)| *destination == target)
        .map(|(source, _)| source.to_string())
}

#[cfg(test)]
mod tests {
    use super::{names_hold, running_holds};

    #[test]
    fn running_holds_accepts_only_the_running_state() {
        let rows = b"halogen-flash|running\nhalogen-search|created\n";
        assert!(running_holds(rows, "halogen-flash"));
        assert!(!running_holds(rows, "halogen-search"));
        assert!(!running_holds(rows, "halogen"));
    }

    #[test]
    fn running_holds_rejects_a_container_being_removed() {
        let rows = b"halogen-flash|removing\n";
        assert!(!running_holds(rows, "halogen-flash"));
    }

    #[test]
    fn names_hold_still_matches_all_states() {
        assert!(names_hold(
            b"halogen-flash\nhalogen-search\n",
            "halogen-search"
        ));
        assert!(!names_hold(b"halogen-flash\n", "halogen"));
    }
}
