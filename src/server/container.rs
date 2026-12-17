// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Container-level server operations — stop, version, sidecar models.

use super::probe::server_answers;
use crate::{config::Config, error::AppResult};

/// Grace period for model stop (seconds).
pub const HFS_GRACE: u32 = 60;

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
    use super::HFS_GRACE;
    use crate::podman::model_stop_name;

    #[test]
    fn test_xenon_grace() {
        assert_eq!(HFS_GRACE, 60);
    }

    #[test]
    fn test_model_stop_name() {
        assert!(model_stop_name("test", "Qwen").contains("Qwen"));
    }
}
