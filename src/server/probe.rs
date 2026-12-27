// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Probing the server port and the processes around a start.

use std::{
    env::{current_exe, var},
    time::{Duration, Instant}
};

use reqwest::Client;

use crate::{
    error::AppResult,
    http::{client_with_timeout, get_json, get_ok, post_json_ok},
    integrations::CLIENT_MODEL_ALIAS
};

/// How long a single probe waits for the server to answer.
const PROBE_TIMEOUT: Duration = Duration::from_secs(3);

/// How long the generation probe waits for one completion.
///
/// A cold checkpoint can take tens of seconds for the first tokens, so this
/// is far longer than the transport probe.
const GENERATION_TIMEOUT: Duration = Duration::from_secs(60);

/// Check if server answers on the given port.
///
/// A server that is not listening answers `false` instead of an error, so a
/// wait loop can poll it while the container starts.
///
/// # Errors
///
/// Returns an error when the HTTP client cannot be created.
pub async fn server_answers(port: u16, api_key: &str) -> AppResult<bool> {
    let client = client_with_timeout(PROBE_TIMEOUT)?;
    Ok(server_answers_with(&client, port, api_key).await)
}

/// The answer of the server on the given port, asked with a prepared client.
///
/// A server that is not listening answers `false` instead of an error, so a
/// wait loop can poll it while the container starts.
async fn server_answers_with(client: &Client, port: u16, api_key: &str) -> bool {
    let url = format!("http://127.0.0.1:{port}/v1/models");
    get_ok(client, &url, api_key).await.unwrap_or(false)
}

/// Check that the server completes a request, not just answers one.
///
/// A port that answers is transport-proof; a model that produces a completion
/// is output-proof. The probe asks the small completion with the stable
/// client model name, so a server that passes it serves the name the clients
/// use. A server that fails or times out answers `false`, and the wait loop
/// keeps polling.
async fn server_generates(client: &Client, port: u16, api_key: &str) -> bool {
    server_generates_with(client, port, api_key, CLIENT_MODEL_ALIAS).await
}

async fn server_generates_with(client: &Client, port: u16, api_key: &str, model: &str) -> bool {
    let url = format!("http://127.0.0.1:{port}/v1/chat/completions");
    let body = serde_json::json!({
        "model": model,
        "messages": [{"role": "user", "content": "ping"}],
        "max_tokens": 1
    });
    post_json_ok(client, &url, api_key, &body)
        .await
        .unwrap_or(false)
}

async fn npu_generation_model(
    client: &Client,
    port: u16,
    api_key: &str,
    wanted: &[String]
) -> Option<String> {
    let url = format!("http://127.0.0.1:{port}/v1/models");
    let listing: serde_json::Value = get_json(client, &url, api_key).await.ok()?;
    listing
        .get("data")?
        .as_array()?
        .iter()
        .filter(|entry| {
            wanted.is_empty()
                || entry
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|id| wanted.iter().any(|name| name == id))
        })
        .filter(|entry| entry.get("task").and_then(serde_json::Value::as_str) == Some("generate"))
        .find_map(|entry| entry.get("id").and_then(serde_json::Value::as_str))
        .map(str::to_string)
}

/// How long a start waits for the server to answer.
///
/// `READY_TIMEOUT` sets the wait in seconds, so a slow disk or a big
/// checkpoint does not need a rebuild to come up in time.
#[must_use]
pub fn ready_timeout() -> Duration {
    var("READY_TIMEOUT")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .map_or(Duration::from_secs(300), Duration::from_secs)
}

/// The compile budget a Loom program package start waits with.
///
/// The first start of a package compiles the program, which takes longer
/// than a checkpoint load, so the package wait never drops below this even
/// when `READY_TIMEOUT` names less. Regular checkpoints keep [`ready_timeout`]
/// as it is.
pub const PACKAGE_READY_FLOOR: Duration = Duration::from_secs(60);

/// How long a start of a Loom program package waits for the server.
///
/// The wait covers the program compile of the first start plus the load of
/// the package, and never drops below [`PACKAGE_READY_FLOOR`].
#[must_use]
pub fn package_ready_timeout() -> Duration {
    ready_timeout().max(PACKAGE_READY_FLOOR)
}

/// Why the wait for the server ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitEnded {
    /// The server answers and completes a request.
    Answered,
    /// The process that starts the server stopped before the answer.
    StarterStopped,
    /// The wait ran out of time.
    TimedOut
}

/// Poll the server until it answers, its starter stops, or time runs out.
///
/// Answering the port is not enough: a server that answers but cannot
/// complete a request is not ready, so every poll that gets a transport
/// answer also asks for one small completion. One HTTP client serves the
/// whole loop, so every poll reuses the same connections.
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
    mut alive: impl FnMut() -> bool
) -> AppResult<WaitEnded> {
    let client = client_with_timeout(PROBE_TIMEOUT)?;
    let generation = client_with_timeout(GENERATION_TIMEOUT)?;
    let started = Instant::now();
    loop {
        if server_answers_with(&client, port, api_key).await
            && server_generates(&generation, port, api_key).await
        {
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

/// Poll the server port until it answers `/v1/models`.
///
/// Use this for a server that serves no model, where a completion cannot be
/// asked yet.
///
/// # Arguments
///
/// * `port` — the port the server answers on.
/// * `api_key` — the key the probe carries, empty when the server needs none.
/// * `timeout` — how long the wait lasts before it gives up.
/// * `alive` — reports whether the process that starts the server still runs.
///
/// # Returns
///
/// [`WaitEnded::Answered`] once the server answers,
/// [`WaitEnded::StarterStopped`] when the starter stops, or
/// [`WaitEnded::TimedOut`] when the wait runs out.
///
/// # Errors
///
/// Returns an error when the HTTP client cannot be created.
pub async fn wait_until_serves(
    port: u16,
    api_key: &str,
    timeout: Duration,
    mut alive: impl FnMut() -> bool
) -> AppResult<WaitEnded> {
    let client = client_with_timeout(PROBE_TIMEOUT)?;
    let started = Instant::now();
    loop {
        if server_answers_with(&client, port, api_key).await {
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

/// Poll the NPU-only server until it completes a request on a served model.
///
/// The NPU models use their own names, so the stable client alias does not
/// exist while the big model stays on disk. The probe reads `/v1/models` and
/// asks the first configured model marked for generation for one token.
///
/// # Arguments
///
/// * `port` — the port the server answers on.
/// * `api_key` — the key the probe carries, empty when the server needs none.
/// * `timeout` — how long the wait lasts before it gives up.
/// * `wanted` — the model ids the configuration names; an empty list accepts
///   any generation model.
/// * `alive` — reports whether the process that starts the server still runs.
///
/// # Returns
///
/// [`WaitEnded::Answered`] once a generation model completes a request,
/// [`WaitEnded::StarterStopped`] when the starter stops, or
/// [`WaitEnded::TimedOut`] when the wait runs out.
///
/// # Errors
///
/// Returns an error when the HTTP client cannot be created.
pub async fn wait_until_npu_answers(
    port: u16,
    api_key: &str,
    timeout: Duration,
    wanted: &[String],
    mut alive: impl FnMut() -> bool
) -> AppResult<WaitEnded> {
    let client = client_with_timeout(PROBE_TIMEOUT)?;
    let generation = client_with_timeout(GENERATION_TIMEOUT)?;
    let started = Instant::now();
    loop {
        if let Some(model) = npu_generation_model(&client, port, api_key, wanted).await
            && server_generates_with(&generation, port, api_key, &model).await
        {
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
    let program = current_exe()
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

#[cfg(test)]
mod tests {
    use super::{
        Duration, PACKAGE_READY_FLOOR, WaitEnded, package_ready_timeout, ready_timeout,
        wait_until_answers, wait_until_npu_answers, wait_until_serves
    };

    #[test]
    fn the_package_wait_never_drops_below_the_compile_floor() {
        assert!(package_ready_timeout() >= PACKAGE_READY_FLOOR);
    }

    #[test]
    fn the_package_wait_raises_the_ready_timeout_and_nothing_below() {
        assert_eq!(
            package_ready_timeout(),
            ready_timeout().max(PACKAGE_READY_FLOOR)
        );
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

    /// A listener on a free port that answers every connection with the
    /// given HTTP response.
    async fn answering_listener(response: &'static [u8]) -> u16 {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let _ = socket.write_all(response).await;
            }
        });
        port
    }

    #[tokio::test]
    async fn a_wait_ends_as_soon_as_the_server_answers() {
        let port = answering_listener(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n{}").await;
        let outcome = wait_until_answers(port, "", Duration::from_secs(30), || true)
            .await
            .unwrap();
        assert_eq!(outcome, WaitEnded::Answered);
    }

    #[tokio::test]
    async fn a_wait_does_not_end_while_the_server_cannot_generate() {
        let port = answering_listener(
            b"HTTP/1.1 500 Internal Server Error\r\ncontent-length: 2\r\n\r\n{}"
        )
        .await;
        let outcome = wait_until_answers(port, "", Duration::from_millis(50), || true)
            .await
            .unwrap();
        assert_eq!(outcome, WaitEnded::TimedOut);
    }

    async fn npu_listener(listing: &'static [u8], chat_status: &'static str) -> u16 {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut buffer = [0_u8; 4096];
                let read = socket.read(&mut buffer).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..read]);
                let (status, body) = if request.starts_with("GET /v1/models") {
                    ("200 OK", listing)
                } else {
                    (chat_status, b"{}".as_slice())
                };
                let header = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(header.as_bytes()).await;
                let _ = socket.write_all(body).await;
            }
        });
        port
    }

    #[tokio::test]
    async fn an_npu_wait_ends_when_a_generation_model_answers() {
        let listing = br#"{"data":[{"id":"qwen3.5-2b","task":"generate"}]}"#;
        let port = npu_listener(listing, "200 OK").await;
        let wanted = vec!["qwen3.5-2b".to_string()];
        let outcome = wait_until_npu_answers(port, "", Duration::from_secs(30), &wanted, || true)
            .await
            .unwrap();
        assert_eq!(outcome, WaitEnded::Answered);
    }

    #[tokio::test]
    async fn an_npu_wait_times_out_without_a_generation_model() {
        let listing = br#"{"data":[{"id":"qwen3-embedding-0.6b","task":"embedding"}]}"#;
        let port = npu_listener(listing, "404 Not Found").await;
        let outcome = wait_until_npu_answers(port, "", Duration::from_millis(50), &[], || true)
            .await
            .unwrap();
        assert_eq!(outcome, WaitEnded::TimedOut);
    }

    #[tokio::test]
    async fn an_npu_wait_ends_when_the_container_stops() {
        let outcome = wait_until_npu_answers(1, "", Duration::from_secs(30), &[], || false)
            .await
            .unwrap();
        assert_eq!(outcome, WaitEnded::StarterStopped);
    }

    #[tokio::test]
    async fn an_npu_wait_ignores_models_the_config_does_not_name() {
        let listing = br#"{"data":[{"id":"other-2b","task":"generate"}]}"#;
        let port = npu_listener(listing, "200 OK").await;
        let wanted = vec!["qwen3.5-2b".to_string()];
        let outcome =
            wait_until_npu_answers(port, "", Duration::from_millis(50), &wanted, || true)
                .await
                .unwrap();
        assert_eq!(outcome, WaitEnded::TimedOut);
    }

    #[tokio::test]
    async fn a_serve_wait_times_out_when_nothing_listens() {
        let outcome = wait_until_serves(1, "", Duration::from_millis(50), || true)
            .await
            .unwrap();
        assert_eq!(outcome, WaitEnded::TimedOut);
    }

    #[tokio::test]
    async fn a_serve_wait_ends_when_the_container_stops() {
        let outcome = wait_until_serves(1, "", Duration::from_secs(30), || false)
            .await
            .unwrap();
        assert_eq!(outcome, WaitEnded::StarterStopped);
    }
}
