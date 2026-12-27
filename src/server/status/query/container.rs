// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! What the containers report from the outside: the state podman sees, the
//! search service answering in its own namespace, and the memory each takes.

use crate::{
    error::AppResult,
    podman::{podman_output, podman_stdout_async},
    server::{
        SEARCH_CONTAINER, container_exists, container_running, status::output::SearchStatus
    }
};

pub async fn container_status(name: &str) -> AppResult<String> {
    podman_stdout_async(&[
        "ps",
        "--format",
        "{{.Status}}",
        "--filter",
        &format!("name=^{name}$")
    ])
    .await
    .map(|status| status.trim().to_string())
}

/// # Notes
///
/// - The probe spawns podman and python and waits on them; the runtime must not
///   block on that, so the whole check runs on a blocking thread.
/// - A panic never returns under `panic = "abort"`; the fallback keeps the
///   probe total without pretending to know a state it did not read.
pub async fn search_status(search_port: u16) -> SearchStatus {
    tokio::task::spawn_blocking(move || {
        if !container_running(SEARCH_CONTAINER) {
            return if container_exists(SEARCH_CONTAINER) {
                SearchStatus::Stopped
            } else {
                SearchStatus::NotSetup
            };
        }
        if search_answers(search_port) {
            SearchStatus::Running
        } else {
            SearchStatus::Unreachable
        }
    })
    .await
    .unwrap_or(SearchStatus::Unreachable)
}

/// The arguments of the health probe inside the search service's namespace.
///
/// The service shares the engine's network namespace and binds `127.0.0.1`
/// there, so a probe from the host cannot reach it even when it is healthy.
fn search_probe_args(search_port: u16) -> Vec<String> {
    let script = format!(
        "import urllib.request; urllib.request.urlopen('http://127.0.0.1:{search_port}/healthz', timeout=2).read()"
    );
    vec![
        "exec".to_string(),
        SEARCH_CONTAINER.to_string(),
        "python3".to_string(),
        "-c".to_string(),
        script,
    ]
}

/// Whether the search service answers `/healthz` in its own namespace.
fn search_answers(search_port: u16) -> bool {
    let args = search_probe_args(search_port);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    podman_output(&refs).is_ok_and(|output| output.status.success())
}

/// The memory the engine and the NPU service take, in kibibytes.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ServiceMemory {
    pub engine: Option<u64>,
    pub npu:    Option<u64>,
    /// Whether the container read failed; the options are then unknown,
    /// not absent.
    pub failed: bool
}

/// The memory each service of a container takes right now.
///
/// One retry covers a transient podman failure; a read that fails both
/// times marks `failed` instead of reading as no memory.
pub fn container_memory(container: &str) -> ServiceMemory {
    let args = ["top", container, "-o", "rss,comm"];
    let attempt = || {
        podman_output(&args)
            .ok()
            .filter(|output| output.status.success())
    };
    match attempt().or_else(attempt) {
        Some(output) => parse_container_top(&String::from_utf8_lossy(&output.stdout)),
        None => ServiceMemory {
            failed: true,
            ..ServiceMemory::default()
        }
    }
}

/// Split the `podman top` lines into the engine and the NPU service memory.
fn parse_container_top(text: &str) -> ServiceMemory {
    let mut memory = ServiceMemory::default();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let (Some(rss), Some(command)) = (parts.next(), parts.next()) else {
            continue;
        };
        let Ok(rss) = rss.parse::<u64>() else {
            continue;
        };
        if command.starts_with("flash_serve") {
            memory.engine = Some(memory.engine.unwrap_or(0) + rss);
        } else if command.starts_with("halogen-npu") {
            memory.npu = Some(memory.npu.unwrap_or(0) + rss);
        }
    }
    memory
}

#[cfg(test)]
mod tests {
    use super::{container_memory, parse_container_top, search_probe_args};
    use crate::server::SEARCH_CONTAINER;

    #[test]
    fn the_search_probe_runs_inside_the_service_namespace() {
        let args = search_probe_args(8732);
        assert_eq!(args[0], "exec");
        assert_eq!(args[1], SEARCH_CONTAINER);
        assert_eq!(args[2], "python3");
        assert!(args[4].contains("127.0.0.1:8732/healthz"));
    }

    #[test]
    fn the_top_lines_split_into_engine_and_npu() {
        let memory = parse_container_top(
            "32998364 flash_serve-qwe\n16606956 halogen-npu\n490348 python3\n"
        );
        assert_eq!(memory.engine, Some(32_998_364));
        assert_eq!(memory.npu, Some(16_606_956));
    }

    #[test]
    fn a_missing_service_stays_a_dash() {
        let memory = parse_container_top("32998364 flash_serve-qwe\n");
        assert_eq!(memory.engine, Some(32_998_364));
        assert_eq!(memory.npu, None);
    }

    #[test]
    fn parse_container_top_ignores_broken_lines() {
        let memory =
            parse_container_top("not-a-number flash_serve-qwe\n123\n\n999 halogen-npu --flag\n");
        assert_eq!(memory.engine, None);
        assert_eq!(memory.npu, Some(999));
    }

    #[test]
    fn a_read_that_fails_is_marked_failed_not_absent() {
        let memory = container_memory("xenon-status-test-missing-container");
        assert!(memory.failed);
        assert_eq!(memory.engine, None);
        assert_eq!(memory.npu, None);
    }
}
