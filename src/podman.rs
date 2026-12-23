// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Shared podman command helpers.

use std::{
    io::Write,
    process::{Command, Stdio}
};

use crate::{
    cli::output::info,
    error::{AppError, AppResult}
};

/// Run a podman command and return the output.
///
/// # Errors
///
/// Returns an error when the command fails to execute.
pub fn podman_output(args: &[&str]) -> AppResult<std::process::Output> {
    Command::new("podman")
        .args(args)
        .output()
        .map_err(|e| AppError::PodmanError {
            command: format!("podman {}", args.join(" ")),
            message: e.to_string()
        })
}

/// Run a podman command and return the stdout as a string.
///
/// # Errors
///
/// Returns an error when the command fails to execute or the output is not
/// valid UTF-8.
pub fn podman_stdout(args: &[&str]) -> AppResult<String> {
    let output = podman_output(args)?;
    String::from_utf8(output.stdout).map_err(|e| AppError::PodmanError {
        command: format!("podman {}", args.join(" ")),
        message: format!("invalid UTF-8: {e}")
    })
}

/// Run a podman command without blocking the async runtime.
///
/// # Arguments
///
/// * `args` — the arguments after the program name.
///
/// # Errors
///
/// Returns an error when podman cannot be spawned.
pub async fn podman_output_async(args: &[&str]) -> AppResult<std::process::Output> {
    tokio::process::Command::new("podman")
        .args(args)
        .output()
        .await
        .map_err(|e| AppError::PodmanError {
            command: format!("podman {}", args.join(" ")),
            message: e.to_string()
        })
}

/// The stdout of a podman command, asked without blocking the runtime.
///
/// # Arguments
///
/// * `args` — the arguments after the program name.
///
/// # Errors
///
/// Returns an error when podman cannot be spawned or answers with a failure.
pub async fn podman_stdout_async(args: &[&str]) -> AppResult<String> {
    let output = podman_output_async(args).await?;
    if !output.status.success() {
        return Err(AppError::PodmanError {
            command: format!("podman {}", args.join(" ")),
            message: String::from_utf8_lossy(&output.stderr).trim().to_string()
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Check if a container is running.
#[must_use]
pub fn container_running(name: &str) -> bool {
    podman_stdout(&["ps", "--format", "{{.Names}}"])
        .is_ok_and(|names| names_hold(names.as_bytes(), name))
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
            Some((name.to_string(), state == "running"))
        })
        .collect())
}

/// The engine container that runs now, when one does.
///
/// The engine containers are named `halogen-…`; the web search container
/// shares the name space but is not the engine.
///
/// # Arguments
///
/// * `states` — the containers of the machine, as [`container_states`] lists
///   them.
#[must_use]
pub fn running_engine_container(states: &[(String, bool)]) -> Option<&str> {
    states
        .iter()
        .find(|(name, running)| {
            *running && name.starts_with("halogen-") && name != SEARCH_CONTAINER
        })
        .map(|(name, _)| name.as_str())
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

/// Stop a container with a timeout.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn container_stop(name: &str, timeout: u32) -> AppResult<()> {
    let output = podman_output(&["stop", "-t", &timeout.to_string(), name])?;
    if !output.status.success() {
        return Err(AppError::PodmanError {
            command: format!("podman stop -t {timeout} {name}"),
            message: String::from_utf8_lossy(&output.stderr).to_string()
        });
    }
    Ok(())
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
pub fn container_rm(name: &str) -> AppResult<()> {
    let refused = podman_output(&["rm", "-f", name])?;
    if refused.status.success() {
        return Ok(());
    }
    remove_network_dependents(name);
    let retried = podman_output(&["rm", "-f", name])?;
    if retried.status.success() {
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
fn remove_network_dependents(name: &str) {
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
fn network_dependents(name: &str) -> AppResult<Vec<String>> {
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

/// Whether the podman answer lists the name.
fn names_hold(stdout: &[u8], name: &str) -> bool {
    String::from_utf8_lossy(stdout)
        .split_whitespace()
        .any(|line| line == name)
}

/// Whether the named container runs, asked without blocking the runtime.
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
    let output = podman_output_async(&["ps", "--format", "{{.Names}}"]).await?;
    Ok(names_hold(&output.stdout, name))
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

/// Run the container command to completion and report a podman failure.
///
/// The command blocks until the container exits. A container that exits
/// non-zero becomes an [`AppError::PodmanError`] naming the exit status.
///
/// # Errors
///
/// Returns an error when the command cannot be spawned or the container
/// exits non-zero.
pub fn run_container_command(cmd: &[String]) -> AppResult<()> {
    let status = Command::new(&cmd[0]).args(&cmd[1..]).status()?;
    if !status.success() {
        return Err(AppError::PodmanError {
            command: "podman run".to_string(),
            message: format!("Container exited with status: {status}")
        });
    }
    Ok(())
}

/// The first meaningful lines podman printed on failure.
///
/// # Arguments
///
/// * `stderr` — the captured standard error of the podman process.
///
/// # Returns
///
/// Up to three trimmed lines, each capped at 200 characters, or an empty
/// string.
///
/// # Examples
///
/// ```
/// use xenon::podman::stderr_detail;
///
/// assert_eq!(stderr_detail("\nError: no device\n"), "Error: no device\n");
/// ```
#[must_use]
pub fn stderr_detail(stderr: &str) -> String {
    let mut detail = String::new();
    for line in stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(3)
    {
        detail.push_str(&line.chars().take(200).collect::<String>());
        detail.push('\n');
    }
    detail
}

/// Whether the named secret exists in the podman store.
#[must_use]
pub fn secret_exists(name: &str) -> bool {
    Command::new("podman")
        .args(["secret", "inspect", name])
        .output()
        .is_ok_and(|output| output.status.success())
}

/// Replace the named secret with the value through its standard input.
///
/// The value never appears in the command line or the podman metadata, so a
/// reader of `ps` or `podman inspect` cannot pick it up.
///
/// # Arguments
///
/// * `name` — the name of the secret in the podman store.
/// * `value` — the bytes the secret holds.
///
/// # Errors
///
/// Returns an error when podman refuses the removal or the creation.
pub fn secret_replace(name: &str, value: &str) -> AppResult<()> {
    if secret_exists(name) {
        let removal = Command::new("podman")
            .args(["secret", "rm", name])
            .output()?;
        if !removal.status.success() {
            return Err(AppError::PodmanError {
                command: format!("podman secret rm {name}"),
                message: String::from_utf8_lossy(&removal.stderr).to_string()
            });
        }
    }
    let mut child = Command::new("podman")
        .args(["secret", "create", name, "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(value.as_bytes())?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(AppError::PodmanError {
            command: format!("podman secret create {name}"),
            message: String::from_utf8_lossy(&output.stderr).to_string()
        });
    }
    Ok(())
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

/// Stop and remove a container (cleanup).
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn container_stop_and_rm(name: &str, timeout: u32) -> AppResult<()> {
    let _ = container_stop(name, timeout);
    container_rm(name)
}

/// The container name of the web search service.
pub const SEARCH_CONTAINER: &str = "halogen-search";

/// Stop the search service.
pub fn stop_search_service() {
    let _ = container_stop(SEARCH_CONTAINER, 5);
    let _ = container_rm(SEARCH_CONTAINER);
}

/// Get the server version from a container's `HALOGEN_IMAGE_VERSION` env.
#[must_use]
pub fn server_version(container_name: &str) -> Option<String> {
    container_env(container_name).ok().and_then(|env| {
        for line in env {
            if let Some(version) = line.strip_prefix("HALOGEN_IMAGE_VERSION=") {
                return Some(version.to_string());
            }
        }
        None
    })
}

/// Check if a server runs without a checkpoint (NPU-only mode).
#[must_use]
pub fn server_without_checkpoint(container_name: &str) -> bool {
    container_env(container_name).is_ok_and(|env| env.iter().any(|line| line == "_hg_npu_alone=1"))
}

/// Get the model stop name (different for NPU-only vs full model).
#[must_use]
pub fn model_stop_name(container_name: &str, label: &str) -> String {
    if server_without_checkpoint(container_name) {
        "the server that runs without a model".to_string()
    } else {
        label.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_hold_matches_whole_names_only() {
        let names = b"halogen-flash\nhalogen-search\n";
        assert!(names_hold(names, "halogen-search"));
        assert!(!names_hold(names, "halogen"));
    }

    #[test]
    fn stderr_detail_takes_the_first_meaningful_lines() {
        assert_eq!(
            stderr_detail("\n  Error: no device  \nmore\n"),
            "Error: no device\nmore\n"
        );
    }

    #[test]
    fn stderr_detail_is_empty_for_blank_output() {
        assert_eq!(stderr_detail("\n   \n"), "");
    }

    #[test]
    fn stderr_detail_stops_after_three_lines() {
        let detail = stderr_detail("one\ntwo\nthree\nfour\nfive");
        assert_eq!(detail, "one\ntwo\nthree\n");
    }

    #[test]
    fn stderr_detail_caps_long_lines() {
        let detail = stderr_detail(&"x".repeat(900));
        assert_eq!(detail.chars().count(), 201);
    }
}
