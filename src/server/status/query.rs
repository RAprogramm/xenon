// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Reading the live server: health, slots, metrics and container state.

use std::collections::HashMap;

use reqwest::Client;

use super::output::SearchStatus;
use crate::{
    error::{AppError, AppResult},
    http::get,
    podman::{podman_output, podman_stdout},
    server::{SEARCH_CONTAINER, container_exists, container_running}
};

pub fn container_status(name: &str) -> AppResult<String> {
    podman_stdout(&[
        "ps",
        "--format",
        "{{.Status}}",
        "--filter",
        &format!("name=^{name}$")
    ])
    .map(|status| status.trim().to_string())
}

#[derive(Debug, Default)]
pub struct HealthResponse {
    pub context:           Option<u64>,
    pub vision:            Option<bool>,
    pub slots:             Option<u32>,
    pub queued:            Option<u32>,
    pub drafter:           Option<String>,
    pub kv_cache_type:     Option<String>,
    pub kv_pool_positions: Option<u64>
}

pub async fn query_health(client: &Client, port: u16, api_key: &str) -> AppResult<HealthResponse> {
    let url = format!("http://127.0.0.1:{port}/health");
    let response = get(client, &url, api_key).await?;
    if !response.status().is_success() {
        return Err(AppError::NetworkError {
            message: format!("Health check failed: {}", response.status())
        });
    }
    let json: serde_json::Value = response.json().await?;
    Ok(HealthResponse {
        context:           json.get("context").and_then(serde_json::Value::as_u64),
        vision:            json
            .get("vision")
            .and_then(|v| v.get("enabled"))
            .and_then(serde_json::Value::as_bool),
        slots:             json
            .get("slots")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u32::try_from(value).ok()),
        queued:            json
            .get("queued")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u32::try_from(value).ok()),
        drafter:           json
            .get("drafter_default")
            .and_then(serde_json::Value::as_str)
            .map(String::from),
        kv_cache_type:     json
            .get("kv_cache")
            .and_then(|v| v.as_str())
            .map(String::from),
        kv_pool_positions: json
            .get("kv_pool_positions")
            .and_then(serde_json::Value::as_u64)
    })
}

/// The models the engine serves on the NPU, with the part resident right now.
///
/// The engine's own report is the single source: `npu.models` names every
/// model the NPU engine serves, `npu.loaded` names the ones resident now.
///
/// # Arguments
///
/// * `client` — the prepared HTTP client.
/// * `port` — the port the server answers on.
/// * `api_key` — the key the probe carries.
///
/// # Returns
///
/// The served ids and the resident ids, both possibly empty.
///
/// # Errors
///
/// Returns an error when the server answers with a failure.
pub async fn query_npu_served(
    client: &Client,
    port: u16,
    api_key: &str
) -> AppResult<(Vec<String>, Vec<String>)> {
    let url = format!("http://127.0.0.1:{port}/health");
    let response = get(client, &url, api_key).await?;
    if !response.status().is_success() {
        return Err(AppError::NetworkError {
            message: format!("Health check failed: {}", response.status())
        });
    }
    let json: serde_json::Value = response.json().await?;
    let ids = |block: &serde_json::Value, field: &str| {
        let Some(items) = block.get(field).and_then(serde_json::Value::as_array) else {
            return Vec::new();
        };
        items
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(String::from)
            .collect::<Vec<String>>()
    };
    let empty = serde_json::Value::Null;
    let npu = json.get("npu").unwrap_or(&empty);
    Ok((ids(npu, "models"), ids(npu, "loaded")))
}

/// The context a slot fills and the slots actually processing a request.
///
/// The engine's `/slots` is the authority for what is in use: `/health`'s
/// `in_flight` also counts held slots that are not generating anything.
#[derive(Debug, Clone, Copy, Default)]
pub struct SlotState {
    pub context_used: Option<u64>,
    pub processing:   Option<u32>
}

/// Read the live slot state from the engine.
///
/// # Arguments
///
/// * `client` — the prepared HTTP client.
/// * `port` — the port the server answers on.
/// * `api_key` — the key the probe carries.
///
/// # Errors
///
/// Returns an error when the engine answers with a failure.
pub async fn query_slot_state(client: &Client, port: u16, api_key: &str) -> AppResult<SlotState> {
    let url = format!("http://127.0.0.1:{port}/slots");
    let response = get(client, &url, api_key).await?;
    if !response.status().is_success() {
        return Err(AppError::NetworkError {
            message: format!("Slot check failed: {}", response.status())
        });
    }
    let json: serde_json::Value = response.json().await?;
    let Some(slots) = json.as_array() else {
        return Ok(SlotState::default());
    };
    let context_used = slots
        .iter()
        .filter_map(|slot| slot.get("n_past").and_then(serde_json::Value::as_u64))
        .max();
    let processing = slots
        .iter()
        .filter(|slot| {
            slot.get("is_processing")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
        })
        .count();
    Ok(SlotState {
        context_used,
        processing: u32::try_from(processing).ok()
    })
}

#[derive(Debug, Clone, Default)]
pub struct MetricsResponse {
    pub decode_tok_s:           Option<f64>,
    pub prompt_tok_s:           Option<f64>,
    pub prompt_tokens_total:    Option<f64>,
    pub generated_tokens_total: Option<f64>,
    pub decode_seconds_total:   Option<f64>,
    pub prompt_seconds_total:   Option<f64>,
    pub requests_total:         Option<u64>,
    pub busy_for_s:             Option<f64>,
    pub draft_tokens_total:     Option<f64>,
    pub draft_accepted_total:   Option<f64>,
    pub compact_total:          Option<u64>,
    pub kv_used_positions:      Option<u64>
}

/// The KV pool counters that count compaction events: a move, a pack, a
/// grow, or a relocation of positions inside the pool.
const COMPACT_COUNTERS: [&str; 4] = [
    "halogen:kv_pool_moves_total",
    "halogen:kv_pool_packs_total",
    "halogen:kv_pool_grows_total",
    "halogen:kv_pool_relocations_total"
];

pub async fn query_metrics(
    client: &Client,
    port: u16,
    api_key: &str
) -> AppResult<MetricsResponse> {
    let url = format!("http://127.0.0.1:{port}/metrics");
    let response = get(client, &url, api_key).await?;
    if !response.status().is_success() {
        return Ok(MetricsResponse::default());
    }
    let text = response.text().await?;
    Ok(parse_metrics_text(&text))
}

fn parse_metrics_text(text: &str) -> MetricsResponse {
    let mut metrics = HashMap::new();
    for line in text.lines() {
        if line.starts_with("llamacpp:") || line.starts_with("halogen:") {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                metrics.insert(parts[0].to_string(), parts[1].to_string());
            }
        }
    }
    let gt = metrics
        .get("llamacpp:tokens_predicted_total")
        .and_then(|s| s.parse::<f64>().ok());
    let gs = metrics
        .get("llamacpp:tokens_predicted_seconds_total")
        .and_then(|s| s.parse::<f64>().ok());
    let pt = metrics
        .get("llamacpp:prompt_tokens_total")
        .and_then(|s| s.parse::<f64>().ok());
    let ps = metrics
        .get("llamacpp:prompt_seconds_total")
        .and_then(|s| s.parse::<f64>().ok());
    let kv_used = metrics
        .get("llamacpp:kv_cache_tokens")
        .and_then(|s| s.parse().ok());
    let requests = metrics
        .get("halogen:requests_total")
        .and_then(|s| s.parse().ok());
    let busy_for = metrics
        .get("halogen:busy_for_seconds")
        .and_then(|s| s.parse().ok());
    let draft_total = metrics
        .get("halogen:draft_tokens_total")
        .and_then(|s| s.parse().ok());
    let draft_accepted = metrics
        .get("halogen:draft_tokens_accepted_total")
        .and_then(|s| s.parse().ok());
    let mut found = false;
    let mut compact = 0u64;
    for key in COMPACT_COUNTERS {
        if let Some(value) = metrics.get(key).and_then(|s| s.parse::<u64>().ok()) {
            found = true;
            compact += value;
        }
    }
    MetricsResponse {
        decode_tok_s:           gt
            .zip(gs)
            .filter(|&(_, seconds)| seconds > 0.0)
            .map(|(tokens, seconds)| tokens / seconds),
        prompt_tok_s:           pt
            .zip(ps)
            .filter(|&(_, seconds)| seconds > 0.0)
            .map(|(tokens, seconds)| tokens / seconds),
        decode_seconds_total:   gs,
        prompt_seconds_total:   ps,
        prompt_tokens_total:    pt,
        generated_tokens_total: gt,
        requests_total:         requests,
        busy_for_s:             busy_for,
        draft_tokens_total:     draft_total,
        draft_accepted_total:   draft_accepted,
        compact_total:          found.then_some(compact),
        kv_used_positions:      kv_used
    }
}
pub async fn search_status(search_port: u16) -> SearchStatus {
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
    pub npu:    Option<u64>
}

/// The memory each service of a container takes right now.
pub fn container_memory(container: &str) -> ServiceMemory {
    let Ok(output) = podman_output(&["top", container, "-o", "rss,comm"]) else {
        return ServiceMemory::default();
    };
    if !output.status.success() {
        return ServiceMemory::default();
    }
    parse_container_top(&String::from_utf8_lossy(&output.stdout))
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
    use super::*;

    #[test]
    fn the_search_probe_runs_inside_the_service_namespace() {
        let args = search_probe_args(8732);
        assert_eq!(args[0], "exec");
        assert_eq!(args[1], SEARCH_CONTAINER);
        assert_eq!(args[2], "python3");
        assert!(args[4].contains("127.0.0.1:8732/healthz"));
    }

    #[test]
    fn parse_metrics_text_handles_empty_and_broken_lines() {
        let parsed = parse_metrics_text("");
        assert!(parsed.decode_tok_s.is_none());
        assert!(parsed.kv_used_positions.is_none());
        let parsed = parse_metrics_text(
            "garbage
llamacpp:kv_cache_tokens not-a-number
halogen:requests_total 7
"
        );
        assert_eq!(parsed.requests_total, Some(7));
        assert!(parsed.kv_used_positions.is_none());
    }

    #[test]
    fn parse_metrics_text_ignores_zero_seconds_and_nan() {
        let parsed = parse_metrics_text(
            "llamacpp:tokens_predicted_total 10
llamacpp:tokens_predicted_seconds_total 0
llamacpp:prompt_tokens_total 5
llamacpp:prompt_seconds_total NaN
"
        );
        assert!(parsed.decode_tok_s.is_none());
        assert!(parsed.prompt_tok_s.is_none());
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
}
