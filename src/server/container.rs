// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Container-level server operations — stop, sidecar models.

use crate::{
    config::Config,
    error::AppResult,
    http::{client_with_timeout, get_json},
    podman::{container_stop, stop_search_service},
    registry::npu::npu_models
};

/// Grace period for model stop (seconds).
pub const STOP_GRACE: u32 = 60;

/// Stop a model container with grace period.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn stop_model(container_name: &str) -> AppResult<()> {
    stop_search_service();
    container_stop(container_name, STOP_GRACE)
}

/// The sidecar models the NPU engine keeps resident right now.
///
/// `/health` names the resident ones under `npu.loaded`. A model that is
/// configured but not resident yet loads on its first request, so the list
/// here is what the engine holds in memory at the moment of the call. When
/// the server reports no NPU section, the model list stands in: every id
/// besides the main model is what the server serves.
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
/// The model ids the NPU engine holds in memory at the moment of the call.
///
/// # Errors
///
/// Returns an error when the model list cannot be read.
pub async fn resident_sidecars(config: &Config) -> AppResult<Vec<String>> {
    let port = config.server_port();
    let api_key = config.api_key_or_empty();
    let client = client_with_timeout(std::time::Duration::from_secs(5))?;
    let health_url = format!("http://127.0.0.1:{port}/health");
    let Ok(health) = get_json::<serde_json::Value>(&client, &health_url, &api_key).await else {
        return Ok(Vec::new());
    };
    if let Some(loaded) = health
        .get("npu")
        .and_then(|npu| npu.get("loaded"))
        .and_then(serde_json::Value::as_array)
    {
        return Ok(loaded
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(String::from)
            .collect());
    }
    let Some(main_model) = health.get("model").and_then(serde_json::Value::as_str) else {
        return Ok(Vec::new());
    };
    let url = format!("http://127.0.0.1:{port}/v1/models");
    let Ok(json) = get_json::<serde_json::Value>(&client, &url, &api_key).await else {
        return Ok(Vec::new());
    };
    let mut sidecars = Vec::new();
    if let Some(data) = json.get("data").and_then(serde_json::Value::as_array) {
        for model in data {
            if let Some(id) = model.get("id").and_then(serde_json::Value::as_str) {
                let configured = npu_models(config).is_some_and(|named| named.contains(id));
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
    use super::STOP_GRACE;
    use crate::podman::model_stop_name;

    #[test]
    fn test_xenon_grace() {
        assert_eq!(STOP_GRACE, 60);
    }

    #[test]
    fn test_model_stop_name() {
        assert!(model_stop_name("test", "Qwen").contains("Qwen"));
    }
}
