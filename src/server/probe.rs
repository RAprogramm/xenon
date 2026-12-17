// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Probing the server port and the processes around a start.

use std::time::{Duration, Instant};

use crate::error::AppResult;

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
}
