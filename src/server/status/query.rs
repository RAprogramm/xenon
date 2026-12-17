// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Reading the live server: health, slots, metrics and container state.

use std::{collections::HashMap, process::Command};

use super::output::SearchStatus;
use crate::{
    error::{AppError, AppResult},
    server::{HFS_SEARCH_CONTAINER, container_running}
};

pub fn container_status(name: &str) -> AppResult<String> {
    let output = Command::new("podman")
        .args([
            "ps",
            "--format",
            "{{.Status}}",
            "--filter",
            &format!("name=^{name}$")
        ])
        .output()?;
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[derive(Debug)]
pub struct HealthResponse {
    pub context:           Option<u64>,
    pub vision:            Option<bool>,
    pub slots:             Option<u32>,
    pub in_flight:         Option<u32>,
    pub queued:            Option<u32>,
    pub drafter:           Option<String>,
    pub kv_cache_type:     Option<String>,
    pub kv_pool_positions: Option<u64>
}

pub async fn query_health(port: u16, api_key: &str) -> AppResult<HealthResponse> {
    let url = format!("http://127.0.0.1:{port}/health");
    let client = crate::http::client()?;
    let response = crate::http::get(&client, &url, api_key).await?;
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
        in_flight:         json
            .get("in_flight")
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

/// The largest context the engine's slots hold right now, in positions, or
/// `None` when the engine reports no per-slot context.
///
/// This is the live context a conversation occupies, distinct from the KV
/// pool: the pool is the shared storage, the context is what a slot fills.
pub async fn query_slots(port: u16, api_key: &str) -> AppResult<Option<u64>> {
    let url = format!("http://127.0.0.1:{port}/slots");
    let client = crate::http::client()?;
    let response = crate::http::get(&client, &url, api_key).await?;
    if !response.status().is_success() {
        return Err(AppError::NetworkError {
            message: format!("Slot check failed: {}", response.status())
        });
    }
    let json: serde_json::Value = response.json().await?;
    let busiest = json.as_array().and_then(|slots| {
        slots
            .iter()
            .filter_map(|slot| slot.get("n_past").and_then(serde_json::Value::as_u64))
            .max()
    });
    Ok(busiest)
}

#[derive(Debug)]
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

pub async fn query_metrics(port: u16, api_key: &str) -> AppResult<MetricsResponse> {
    let url = format!("http://127.0.0.1:{port}/metrics");
    let client = crate::http::client()?;
    let response = crate::http::get(&client, &url, api_key).await?;
    if !response.status().is_success() {
        return Ok(MetricsResponse {
            decode_tok_s:           None,
            prompt_tok_s:           None,
            prompt_tokens_total:    None,
            generated_tokens_total: None,
            decode_seconds_total:   None,
            prompt_seconds_total:   None,
            requests_total:         None,
            busy_for_s:             None,
            draft_tokens_total:     None,
            draft_accepted_total:   None,
            compact_total:          None,
            kv_used_positions:      None
        });
    }

    let text = response.text().await?;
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

    Ok(MetricsResponse {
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
    })
}

pub fn search_status() -> SearchStatus {
    if container_running(HFS_SEARCH_CONTAINER) {
        SearchStatus::Running
    } else if crate::server::container_exists(HFS_SEARCH_CONTAINER) {
        SearchStatus::Stopped
    } else {
        SearchStatus::NotSetup
    }
}
/// The memory the engine and the NPU service take, in kibibytes.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ServiceMemory {
    pub engine: Option<u64>,
    pub npu:    Option<u64>
}

/// The memory each service of a container takes right now.
pub fn container_memory(container: &str) -> ServiceMemory {
    let Ok(output) = Command::new("podman")
        .args(["top", container, "-o", "rss,comm"])
        .output()
    else {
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
}
