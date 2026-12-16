// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Server runtime — run, stop, status, use, npu serve.

pub mod npu_serve;
pub mod run;
pub mod status;
pub mod stop;
pub mod use_cmd;

use std::time::{Duration, Instant};

pub use npu_serve::{serve_npu, start_server_only};
pub use run::{RunOptions, run_model};
pub use status::{StatusOutput, server_status};
pub use stop::stop_server;
pub use use_cmd::{EngineOptions, UseOptions, use_model};

use crate::{
    config::Config,
    error::{AppError, AppResult},
    podman::{model_stop_name, stop_search_service},
    registry::models::ModelKey
};
pub use crate::{
    podman::{container_exists, container_running, server_without_checkpoint},
    registry::{running_model_key, server_running}
};

/// Grace period for model stop (seconds).
pub const HFS_GRACE: u32 = 60;

/// Start the web search service once the container is up.
///
/// A freshly spawned container needs a moment, and the search service is of
/// no use while the server does not answer, so the start waits for the
/// container first. A service that still fails is reported, never passed
/// over in silence.
///
/// # Arguments
///
/// * `config` — the configuration of the machine.
/// * `container_name` — the container the search service waits for.
///
/// # Returns
///
/// The task that waits and starts.
pub(crate) fn spawn_search_when_up(
    config: &Config,
    container_name: &str
) -> tokio::task::JoinHandle<()> {
    use crate::config::search::{search_configured, start_service};

    if !search_configured(config) {
        return tokio::spawn(async {});
    }

    let config = config.clone();
    let container = container_name.to_string();

    tokio::spawn(async move {
        for _ in 0..60 {
            if container_running(&container) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }

        if !container_running(&container) {
            return;
        }

        if !crate::config::search::search_dir().exists() {
            crate::cli::output::info(
                "Web search is configured but not installed. Run `xenon search install`."
            );
            return;
        }

        if let Err(error) = start_service(&config).await {
            crate::cli::output::warn(&format!(
                "xenon could not start the search service: {error}"
            ));
        }
    })
}

/// The folder every start log lands in.
///
/// # Returns
///
/// The state directory of the user with the `xenon/logs` suffix.
#[must_use]
pub fn log_dir() -> std::path::PathBuf {
    dirs::state_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join(".local/state")))
        .unwrap_or_else(|| std::path::PathBuf::from(".local/state"))
        .join("xenon/logs")
}

/// The folder the widget files land in.
///
/// # Returns
///
/// The state directory of the user with the `xenon/widget` suffix.
#[must_use]
pub fn widget_dir() -> std::path::PathBuf {
    dirs::state_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join(".local/state")))
        .unwrap_or_else(|| std::path::PathBuf::from(".local/state"))
        .join("xenon/widget")
}

/// A fresh timestamped log file name under the log directory.
///
/// # Arguments
///
/// * `prefix` — the leading part of the file name.
///
/// # Errors
///
/// Returns an error when the log directory cannot be created.
pub fn new_log_file(prefix: &str) -> AppResult<std::path::PathBuf> {
    let dir = log_dir();
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join(format!(
        "{prefix}-{}.log",
        chrono::Local::now().format("%Y-%m-%d-%H-%M-%S")
    )))
}

/// Stop a model container with grace period.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn stop_model(container_name: &str) -> AppResult<()> {
    crate::podman::stop_search_service();
    crate::podman::container_stop(container_name, HFS_GRACE)
}

/// Get server version from container.
#[must_use]
pub fn server_version(container_name: &str) -> Option<String> {
    crate::podman::server_version(container_name)
}

/// Pre-flight check before starting a model.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn check_start_preflight(model: ModelKey) -> AppResult<()> {
    if std::env::var("HFS_SKIP_PREFLIGHT").unwrap_or_default() == "1" {
        return Ok(());
    }

    let min_mem = min_free_mem_gib_for_model(model);
    let free = crate::registry::npu::host_memory_gib();

    if let Some(free_gib) = free
        && free_gib < min_mem
    {
        return Err(AppError::InsufficientResources {
            resource: "host memory".to_string(),
            have:     free_gib,
            need:     min_mem
        });
    }

    Ok(())
}

const fn min_free_mem_gib_for_model(model: ModelKey) -> u64 {
    match model {
        ModelKey::Inkling | ModelKey::Flint => 8,
        ModelKey::Qwen | ModelKey::Qwen27B => 16,
        ModelKey::Qwen4_35B => 32
    }
}

/// Check if setup is currently running.
///
/// The pattern names the binary and the command, so a shell that merely
/// mentions the setup does not pass for one.
///
/// # Returns
///
/// `true` when a setup process is running.
#[must_use]
pub fn setup_running() -> bool {
    let program = std::env::current_exe()
        .ok()
        .and_then(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().to_string())
        })
        .unwrap_or_else(|| "xenon".to_string());
    let pattern = format!("(^|/){program} setup( |$)");

    let output = std::process::Command::new("pgrep")
        .args(["-f", &pattern])
        .output();
    matches!(output, Ok(out) if out.status.success())
}

/// Get the last used model.
#[must_use]
pub fn last_used_model() -> Option<ModelKey> {
    crate::config::state::last_used_model().and_then(|s| s.parse().ok())
}

/// Set the last used model.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn set_last_used_model(model: ModelKey) -> AppResult<()> {
    crate::config::state::set_last_used_model(&model.to_string())
}

/// Check if a process is alive (not zombie).
#[must_use]
pub fn detached_alive(pid: u32) -> bool {
    if std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .status()
        .map_or(true, |s| !s.success())
    {
        return false;
    }

    let output = std::process::Command::new("ps")
        .args(["-o", "state=", "-p", &pid.to_string()])
        .output();

    match output {
        Ok(out) => {
            let state = String::from_utf8_lossy(&out.stdout).trim().to_string();
            !state.starts_with('Z')
        }
        _ => false
    }
}

/// Get the search container name.
pub const HFS_SEARCH_CONTAINER: &str = "halogen-search";

/// Stop search service.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn search_down() -> AppResult<()> {
    crate::podman::container_stop_and_rm(HFS_SEARCH_CONTAINER, 5)
}

/// Check if server answers on the given port.
///
/// A server that is not listening answers `false` instead of an error, so a
/// wait loop can poll it while the container starts.
///
/// # Errors
///
/// Returns an error when the HTTP client cannot be created.
pub async fn server_answers(port: u16, api_key: &str) -> AppResult<bool> {
    let url = format!("http://127.0.0.1:{port}/v1/models");
    let client = crate::http::client_with_timeout(std::time::Duration::from_secs(3))?;
    let mut req = client.get(&url);
    if !api_key.is_empty() {
        req = req.header("Authorization", format!("Bearer {api_key}"));
    }
    Ok(req.send().await.is_ok_and(|r| r.status().is_success()))
}

/// How long a start waits for the server to answer.
///
/// `READY_TIMEOUT` sets the wait in seconds, so a slow disk or a big
/// checkpoint does not need a rebuild to come up in time.
#[must_use]
pub fn ready_timeout() -> Duration {
    std::env::var("READY_TIMEOUT")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .map_or(Duration::from_secs(300), Duration::from_secs)
}

/// Why the wait for the server ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitEnded {
    /// The server answers.
    Answered,
    /// The process that starts the server stopped before the answer.
    StarterStopped,
    /// The wait ran out of time.
    TimedOut
}

/// Poll the server until it answers, its starter stops, or time runs out.
///
/// # Arguments
///
/// * `port` — the port the server answers on.
/// * `api_key` — the key the probe carries, empty when the server needs none.
/// * `timeout` — how long the wait lasts before it gives up.
/// * `alive` — reports whether the process that starts the server still runs.
///
/// # Errors
///
/// Returns an error when the HTTP client cannot be created.
pub async fn wait_until_answers(
    port: u16,
    api_key: &str,
    timeout: Duration,
    alive: impl Fn() -> bool
) -> AppResult<WaitEnded> {
    let started = Instant::now();

    loop {
        if server_answers(port, api_key).await? {
            return Ok(WaitEnded::Answered);
        }
        if !alive() {
            return Ok(WaitEnded::StarterStopped);
        }
        if started.elapsed() >= timeout {
            return Ok(WaitEnded::TimedOut);
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

/// The sidecar models the running server serves.
///
/// The list stays empty when the server is down, answers with an error, or
/// serves no sidecar model.
///
/// # Arguments
///
/// * `config` — the configuration the port and the API key come from.
///
/// # Returns
///
/// The model ids the server serves besides its main model.
///
/// # Errors
///
/// Returns an error when the model list cannot be read.
pub async fn served_sidecars(config: &Config) -> AppResult<Vec<String>> {
    let port = config.server_port();
    let api_key = config.api_key_or_empty();

    if !server_answers(port, &api_key).await.unwrap_or(false) {
        return Ok(Vec::new());
    }

    let client = crate::http::client_with_timeout(std::time::Duration::from_secs(5))?;
    let url = format!("http://127.0.0.1:{port}/v1/models");
    let Ok(json) = crate::http::get_json::<serde_json::Value>(&client, &url, &api_key).await
    else {
        return Ok(Vec::new());
    };

    let health_url = format!("http://127.0.0.1:{port}/health");
    let Ok(health) =
        crate::http::get_json::<serde_json::Value>(&client, &health_url, &api_key).await
    else {
        return Ok(Vec::new());
    };
    let Some(main_model) = health.get("model").and_then(serde_json::Value::as_str) else {
        return Ok(Vec::new());
    };

    let mut sidecars = Vec::new();
    if let Some(data) = json.get("data").and_then(serde_json::Value::as_array) {
        for model in data {
            if let Some(id) = model.get("id").and_then(serde_json::Value::as_str) {
                let configured = crate::registry::npu::npu_models(config)
                    .is_some_and(|named| named.contains(id));
                if main_model != id || configured {
                    sidecars.push(id.to_string());
                }
            }
        }
    }

    Ok(sidecars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_min_free_mem() {
        assert_eq!(min_free_mem_gib_for_model(ModelKey::Qwen), 16);
        assert_eq!(min_free_mem_gib_for_model(ModelKey::Qwen27B), 16);
        assert_eq!(min_free_mem_gib_for_model(ModelKey::Qwen4_35B), 32);
        assert_eq!(min_free_mem_gib_for_model(ModelKey::Inkling), 8);
        assert_eq!(min_free_mem_gib_for_model(ModelKey::Flint), 8);
    }

    #[test]
    fn test_xenon_grace() {
        assert_eq!(HFS_GRACE, 60);
    }

    #[test]
    fn test_model_stop_name() {
        assert!(model_stop_name("test", "Qwen").contains("Qwen"));
    }

    #[test]
    fn test_new_log_file() {
        let path = new_log_file("test").unwrap();
        assert!(path.to_string_lossy().contains("test-"));
        assert!(path.to_string_lossy().ends_with(".log"));
    }

    #[tokio::test]
    async fn a_wait_gives_up_when_the_time_runs_out() {
        let outcome = wait_until_answers(1, "", Duration::from_millis(50), || true)
            .await
            .unwrap();
        assert_eq!(outcome, WaitEnded::TimedOut);
    }

    #[tokio::test]
    async fn a_wait_ends_when_the_starter_stops() {
        let outcome = wait_until_answers(1, "", Duration::from_secs(30), || false)
            .await
            .unwrap();
        assert_eq!(outcome, WaitEnded::StarterStopped);
    }

    #[tokio::test]
    async fn a_wait_ends_as_soon_as_the_server_answers() {
        use tokio::io::AsyncWriteExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let _ = socket
                    .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n{}")
                    .await;
            }
        });

        let outcome = wait_until_answers(port, "", Duration::from_secs(30), || true)
            .await
            .unwrap();
        assert_eq!(outcome, WaitEnded::Answered);
    }
}
