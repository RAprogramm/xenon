// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Probing the server port and the processes around a start.

use std::time::{Duration, Instant};

use reqwest::Client;

use crate::error::AppResult;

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
    let client = crate::http::client_with_timeout(PROBE_TIMEOUT)?;
    Ok(server_answers_with(&client, port, api_key).await)
}

/// The answer of the server on the given port, asked with a prepared client.
///
/// A server that is not listening answers `false` instead of an error, so a
/// wait loop can poll it while the container starts.
async fn server_answers_with(client: &Client, port: u16, api_key: &str) -> bool {
    let url = format!("http://127.0.0.1:{port}/v1/models");
    crate::http::get_ok(client, &url, api_key)
        .await
        .unwrap_or(false)
}

/// Check that the server completes a request, not just answers one.
///
/// A port that answers is transport-proof; a model that produces a completion
/// is output-proof. The probe asks the small completion with the stable
/// client model name, so a server that passes it serves the name the clients
/// use. A server that fails or times out answers `false`, and the wait loop
/// keeps polling.
async fn server_generates(client: &Client, port: u16, api_key: &str) -> bool {
    let url = format!("http://127.0.0.1:{port}/v1/chat/completions");
    let body = serde_json::json!({
        "model": crate::integrations::CLIENT_MODEL_ALIAS,
        "messages": [{"role": "user", "content": "ping"}],
        "max_tokens": 1
    });
    crate::http::post_json_ok(client, &url, api_key, &body)
        .await
        .unwrap_or(false)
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
    let client = crate::http::client_with_timeout(PROBE_TIMEOUT)?;
    let generation = crate::http::client_with_timeout(GENERATION_TIMEOUT)?;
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

#[cfg(test)]
mod tests {
    use super::{Duration, WaitEnded, wait_until_answers};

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

    #[tokio::test]
    async fn a_wait_does_not_end_while_the_server_cannot_generate() {
        use tokio::io::AsyncWriteExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let _ = socket
                    .write_all(
                        b"HTTP/1.1 500 Internal Server Error\r\ncontent-length: 2\r\n\r\n{}"
                    )
                    .await;
            }
        });

        let outcome = wait_until_answers(port, "", Duration::from_millis(50), || true)
            .await
            .unwrap();
        assert_eq!(outcome, WaitEnded::TimedOut);
    }
}
