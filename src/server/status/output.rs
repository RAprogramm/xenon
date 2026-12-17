// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The status answer the CLI builds and prints.

use super::query::{container_status, query_health, query_metrics, query_slots, search_status};
use crate::{
    config::Config,
    error::AppResult,
    podman::container_env,
    registry::models::ModelKey,
    server::{last_used_model, running_model_key, server_without_checkpoint},
    weights::freshness_for
};

/// Status output structure.
#[derive(Debug, Clone)]
pub struct StatusOutput {
    pub model:                  Option<ModelKey>,
    pub container_status:       String,
    pub version:                Option<String>,
    pub port:                   u16,
    pub last_used:              Option<ModelKey>,
    pub context:                Option<u64>,
    pub context_used_positions: Option<u64>,
    pub vision:                 Option<bool>,
    pub slots:                  Option<u32>,
    pub in_flight:              Option<u32>,
    pub queued:                 Option<u32>,
    pub decode_tok_s:           Option<f64>,
    pub prompt_tok_s:           Option<f64>,
    pub prompt_tokens_total:    Option<f64>,
    pub generated_tokens_total: Option<f64>,
    pub decode_seconds_total:   Option<f64>,
    pub prompt_seconds_total:   Option<f64>,
    pub requests_total:         Option<u64>,
    pub busy_for_s:             Option<f64>,
    pub drafter:                Option<String>,
    pub draft_tokens_total:     Option<f64>,
    pub draft_accepted_total:   Option<f64>,
    pub compact_total:          Option<u64>,
    pub kv_cache_type:          Option<String>,
    pub kv_pool_positions:      Option<u64>,
    pub kv_used_positions:      Option<u64>,
    pub npu_sidecars:           Vec<String>,
    pub weights_freshness:      Option<String>,
    pub update_hint:            Option<String>,
    pub search_status:          SearchStatus
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchStatus {
    Running,
    Stopped,
    NotSetup
}

impl StatusOutput {
    /// The status of a server nothing runs on: no model, no counters.
    ///
    /// The callers that show a running server take this and fill in what
    /// they know.
    ///
    /// # Arguments
    ///
    /// * `port` — the port the server answers on.
    #[must_use]
    pub fn idle(port: u16) -> Self {
        Self {
            model: None,
            container_status: String::new(),
            version: None,
            port,
            last_used: last_used_model(),
            context: None,
            context_used_positions: None,
            vision: None,
            slots: None,
            in_flight: None,
            queued: None,
            decode_tok_s: None,
            prompt_tok_s: None,
            prompt_tokens_total: None,
            generated_tokens_total: None,
            decode_seconds_total: None,
            prompt_seconds_total: None,
            requests_total: None,
            busy_for_s: None,
            drafter: None,
            draft_tokens_total: None,
            draft_accepted_total: None,
            compact_total: None,
            kv_cache_type: None,
            kv_pool_positions: None,
            kv_used_positions: None,
            npu_sidecars: Vec::new(),
            weights_freshness: None,
            update_hint: None,
            search_status: search_status()
        }
    }
}

/// The status of a server that runs the NPU models alone.
fn npu_only_status(key: ModelKey, status: &str, port: u16, sidecars: Vec<String>) -> StatusOutput {
    let mut output = StatusOutput::idle(port);
    output.model = Some(key);
    output.container_status = format!("NPU-only ({status})");
    output.npu_sidecars = sidecars;

    output
}

/// The status of a server that runs the full model.
async fn running_status(
    config: &Config,
    key: ModelKey,
    status: String,
    port: u16,
    api_key: &str
) -> AppResult<StatusOutput> {
    let health = query_health(port, api_key).await?;
    let metrics = query_metrics(port, api_key).await?;
    let context_used = query_slots(port, api_key).await.unwrap_or(None);

    let version = container_env(key.container_name())?
        .into_iter()
        .find(|line| line.starts_with("HALOGEN_IMAGE_VERSION="))
        .and_then(|line| {
            line.strip_prefix("HALOGEN_IMAGE_VERSION=")
                .map(String::from)
        });

    let sidecars = crate::server::served_sidecars(config).await?;

    let mut output = StatusOutput::idle(port);
    output.model = Some(key);
    output.container_status = status;
    output.version = version;
    output.context = health.context;
    output.context_used_positions = context_used;
    output.vision = health.vision;
    output.slots = health.slots;
    output.in_flight = health.in_flight;
    output.queued = health.queued;
    output.decode_tok_s = metrics.decode_tok_s;
    output.prompt_tok_s = metrics.prompt_tok_s;
    output.prompt_tokens_total = metrics.prompt_tokens_total;
    output.generated_tokens_total = metrics.generated_tokens_total;
    output.decode_seconds_total = metrics.decode_seconds_total;
    output.prompt_seconds_total = metrics.prompt_seconds_total;
    output.requests_total = metrics.requests_total;
    output.busy_for_s = metrics.busy_for_s;
    output.drafter = health.drafter;
    output.draft_tokens_total = metrics.draft_tokens_total;
    output.draft_accepted_total = metrics.draft_accepted_total;
    output.compact_total = metrics.compact_total;
    output.kv_cache_type = health.kv_cache_type;
    output.kv_pool_positions = health.kv_pool_positions;
    output.kv_used_positions = metrics.kv_used_positions;
    output.npu_sidecars = sidecars;
    output.weights_freshness =
        freshness_for(config, key, &crate::registry::model_dir(key, config))?;

    Ok(output)
}

/// The status of a machine where no model runs.
fn stopped_status(port: u16) -> StatusOutput {
    let mut output = StatusOutput::idle(port);
    output.container_status = "not running".to_string();

    output
}

/// The report for a server that does not run.
///
/// # Arguments
///
/// * `config` — the configuration the update hint comes from.
/// * `port` — the port the server would answer on.
/// * `installed_version` — the version the local image carries.
fn stopped_report(config: &Config, port: u16, installed_version: Option<String>) -> StatusOutput {
    let mut output = stopped_status(port);
    output.version = installed_version;
    output.update_hint = image_update_hint(config);

    output
}

/// The status of a server that answers without any model loaded.
fn bare_server_status(port: u16, status: &str) -> StatusOutput {
    let mut output = StatusOutput::idle(port);
    output.container_status = format!("running without a model ({status})");

    output
}

/// Get server status.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn server_status(config: &Config) -> AppResult<StatusOutput> {
    let port = config.server_port();
    let api_key = config.api_key_or_empty();
    let installed_version = config
        .halogen_image
        .as_deref()
        .and_then(|image| crate::config::images::image_version_local(image).ok());

    let Some(key) = running_model_key()? else {
        return Ok(stopped_report(config, port, installed_version));
    };

    let container = key.container_name();
    let status = container_status(container)?;

    if status.is_empty() {
        return Ok(stopped_report(config, port, installed_version));
    }

    if server_without_checkpoint(container) {
        let sidecars = crate::server::served_sidecars(config).await?;
        let mut output = if sidecars.is_empty() {
            bare_server_status(port, &status)
        } else {
            npu_only_status(key, &status, port, sidecars)
        };
        output.version = installed_version;
        output.update_hint = image_update_hint(config);
        return Ok(output);
    }

    let mut output = running_status(config, key, status, port, &api_key).await?;
    output.update_hint = image_update_hint(config);
    Ok(output)
}

/// The image update the upstream registry carries over the configured image.
///
/// The single source of the verdict lives in the registry; the status only
/// renders it.
fn image_update_hint(config: &Config) -> Option<String> {
    crate::registry::upstream::engine_update(config).available()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_search_status_enum() {
        assert_eq!(SearchStatus::Running, SearchStatus::Running);
        assert_ne!(SearchStatus::Running, SearchStatus::Stopped);
    }
}
