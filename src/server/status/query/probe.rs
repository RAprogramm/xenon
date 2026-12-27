// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! What the engine says about itself: its health, the models it serves on the
//! NPU, and the slots it is filling right now.

use reqwest::Client;

use crate::{
    error::{AppError, AppResult},
    http::get
};

#[derive(Debug, Default)]
pub struct HealthResponse {
    pub context:           Option<u64>,
    pub vision:            Option<bool>,
    pub slots:             Option<u32>,
    pub queued:            Option<u32>,
    pub drafter:           Option<String>,
    pub kv_cache_type:     Option<String>,
    pub kv_pool_positions: Option<u64>,
    /// Whether the engine version matches the API version, as `/health`
    /// states it: a Loom program runs on the package's own runtime, so its
    /// health answers `false` here.
    pub version_match:     Option<bool>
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
            .and_then(serde_json::Value::as_u64),
        version_match:     json
            .get("version")
            .and_then(|version| version.get("match"))
            .and_then(serde_json::Value::as_bool)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{http::client, testing::mock_server::MockServer};

    /// A health answer with the cache and version fields a server names.
    fn health_answer(kv_cache: &str, version_match: bool) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "context": 262_144,
            "slots": 8,
            "kv_cache": kv_cache,
            "kv_pool_positions": 262_144,
            "version": { "api": "0.25.0", "engine": "0.3.0", "match": version_match }
        }))
        .expect("the health answer serializes")
    }

    #[tokio::test]
    async fn a_loom_health_names_the_mismatch_and_the_program_pool() {
        let server = MockServer::start(|_route, _body| health_answer("loom", false));
        let client = client().expect("the http client");
        let health = query_health(&client, server.port, "")
            .await
            .expect("the health answer");
        assert_eq!(health.kv_cache_type.as_deref(), Some("loom"));
        assert_eq!(health.kv_pool_positions, Some(262_144));
        assert_eq!(health.version_match, Some(false));
    }

    #[tokio::test]
    async fn a_checkpoint_health_carries_the_version_match() {
        let server = MockServer::start(|_route, _body| health_answer("bf16", true));
        let client = client().expect("the http client");
        let health = query_health(&client, server.port, "")
            .await
            .expect("the health answer");
        assert_eq!(health.kv_cache_type.as_deref(), Some("bf16"));
        assert_eq!(health.version_match, Some(true));
    }

    #[tokio::test]
    async fn a_health_without_the_version_block_names_no_match() {
        let server = MockServer::start(|_route, _body| {
            serde_json::to_vec(&serde_json::json!({ "kv_cache": "bf16" }))
                .expect("the health answer serializes")
        });
        let client = client().expect("the http client");
        let health = query_health(&client, server.port, "")
            .await
            .expect("the health answer");
        assert_eq!(health.version_match, None);
    }
}
