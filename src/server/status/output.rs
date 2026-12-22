// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The status answer the CLI builds and prints.

use super::query::{
    MetricsResponse, container_memory, container_status, query_health, query_metrics,
    query_served_models, query_slots, search_status
};
use crate::{
    config::{Config, images::image_version_local},
    error::AppResult,
    http::client,
    podman::server_version,
    registry::{model_dir, models::ModelKey, npu::model_size_bytes, upstream::engine_update},
    server::{
        last_used_model, metrics::record, resident_sidecars, running_model_key,
        server_without_checkpoint
    },
    weights::freshness_for
};

/// The state a models row reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelRowState {
    /// The main model, ready and answering.
    Ready,
    /// A model the engine holds in memory right now.
    Resident,
    /// A model the server serves that loads on its first request.
    OnRequest
}

/// One loaded model row, built once and rendered by both status printers.
#[derive(Debug, Clone)]
pub struct ModelRow {
    /// The machine-readable id of the model.
    pub id:           String,
    /// The name the terminal shows.
    pub label:        String,
    /// The state of the row.
    pub state:        ModelRowState,
    /// The memory the model takes, in bytes.
    pub memory_bytes: Option<u64>,
    /// The command that stops the model, or an em dash when there is
    /// nothing to stop.
    pub stop_command: String,
    /// The weights folder the model runs from, when it is an added model.
    pub source:       Option<String>
}

/// Status output structure.
#[derive(Debug, Clone, Default)]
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
    pub metrics:                MetricsResponse,
    pub drafter:                Option<String>,
    pub kv_cache_type:          Option<String>,
    pub kv_pool_positions:      Option<u64>,
    pub npu_sidecars:           Vec<String>,
    /// The model ids the server serves beside the main model, resident and
    /// loading-on-request alike.
    pub served_models:          Vec<String>,
    pub weights_freshness:      Option<String>,
    pub update_hint:            Option<String>,
    pub search_status:          SearchStatus
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SearchStatus {
    Running,
    #[default]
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
            metrics: MetricsResponse::default(),
            drafter: None,
            kv_cache_type: None,
            kv_pool_positions: None,
            npu_sidecars: Vec::new(),
            served_models: Vec::new(),
            weights_freshness: None,
            update_hint: None,
            search_status: search_status()
        }
    }

    /// The model rows: the main model and every model the server serves.
    ///
    /// The rows stay empty when the server does not run or names no model.
    /// Each served id gets a row that says whether the engine holds it in
    /// memory or loads it on the first request. An NPU-only status carries
    /// no row of its own, only its sidecars.
    #[must_use]
    pub fn model_rows(&self) -> Vec<ModelRow> {
        self.rows_for(crate::registry::running_added_model())
    }

    /// Build the rows from the served facts and the added model.
    ///
    /// The added model, when the machine runs one, names the row the main
    /// model takes: its id, its label, and the weights folder it runs from.
    fn rows_for(&self, added: Option<(String, String, std::path::PathBuf)>) -> Vec<ModelRow> {
        let mut rows = Vec::new();
        if !self.is_running() {
            return rows;
        }
        let Some(key) = self.model else {
            return rows;
        };
        let npu_only = self.container_status.contains("NPU-only");
        let memory = container_memory(key.container_name());
        if !npu_only {
            let stop = if self.npu_sidecars.is_empty() {
                "xenon start"
            } else {
                "xenon model npu serve"
            };
            let (id, label, source) = match added {
                Some((added_key, added_label, dir)) => {
                    (added_key, added_label, Some(dir.display().to_string()))
                }
                None => (key.to_string(), key.label().to_string(), None)
            };
            rows.push(ModelRow {
                id,
                label,
                state: ModelRowState::Ready,
                memory_bytes: memory.engine.map(|kib| kib.saturating_mul(1024)),
                stop_command: stop.to_string(),
                source
            });
        }
        for id in &self.npu_sidecars {
            rows.push(ModelRow {
                id:           id.clone(),
                label:        id.clone(),
                state:        ModelRowState::Resident,
                memory_bytes: model_size_bytes(id),
                stop_command: format!("xenon model npu stop {id}"),
                source:       None
            });
        }
        for id in &self.served_models {
            if self.npu_sidecars.contains(id) {
                continue;
            }
            rows.push(ModelRow {
                id:           id.clone(),
                label:        id.clone(),
                state:        ModelRowState::OnRequest,
                memory_bytes: model_size_bytes(id),
                stop_command: "—".to_string(),
                source:       None
            });
        }
        rows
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
    let client = client()?;
    let (health, metrics, context_used, sidecars, served) = tokio::join!(
        query_health(&client, port, api_key),
        query_metrics(&client, port, api_key),
        query_slots(&client, port, api_key),
        crate::server::resident_sidecars(config),
        query_served_models(&client, port, api_key)
    );
    let health = health.unwrap_or_default();
    let metrics = metrics.unwrap_or_default();
    let context_used = context_used.unwrap_or(None);
    let sidecars = sidecars?;
    let served = served_beside_main(served.unwrap_or_default(), health.served_model.as_deref());
    let version = server_version(key.container_name());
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
    output.metrics = metrics;
    output.drafter = health.drafter;
    output.kv_cache_type = health.kv_cache_type;
    output.kv_pool_positions = health.kv_pool_positions;
    output.npu_sidecars = sidecars;
    output.served_models = served;
    output.weights_freshness = freshness_for(config, key, &model_dir(key, config))?;
    Ok(output)
}

/// The served ids that are not the main model: the ones that get a row
/// beside the main model.
fn served_beside_main(served: Vec<String>, main: Option<&str>) -> Vec<String> {
    served
        .into_iter()
        .filter(|id| main != Some(id.as_str()))
        .collect()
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
        .and_then(|image| image_version_local(image).ok());
    let Some(key) = running_model_key()? else {
        return Ok(stopped_report(config, port, installed_version));
    };
    let container = key.container_name();
    let status = container_status(container)?;
    if status.is_empty() {
        return Ok(stopped_report(config, port, installed_version));
    }
    if server_without_checkpoint(container) {
        let sidecars = resident_sidecars(config).await?;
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
    record(&output);
    Ok(output)
}

/// The image update the upstream registry carries over the configured image.
///
/// The single source of the verdict lives in the registry; the status only
/// renders it.
fn image_update_hint(config: &Config) -> Option<String> {
    engine_update(config).available()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::mock_server::MockServer;

    /// The ten ids the live server answers on `/v1/models`: the main model
    /// and the nine it serves beside it.
    const SERVED: [&str; 10] = [
        "halogen-qwen4-35b-a3b",
        "decider-0.8b",
        "halogen-spotter-0.6b",
        "qwen3-asr-0.6b",
        "qwen3-embedding-0.6b",
        "qwen3-reranker-0.6b",
        "qwen3-tts-0.6b-customvoice",
        "qwen3.5-2b",
        "qwen3guard-gen-0.6b",
        "qwen3guard-stream-0.6b"
    ];

    /// The ids the engine holds in memory, as `/health` names them.
    const RESIDENT: [&str; 2] = ["halogen-spotter-0.6b", "qwen3-tts-0.6b-customvoice"];

    /// The mock server answer: `/v1/models` lists the served ids, `/health`
    /// names the main model and the resident ones.
    fn served_answer(route: &str, _body: &[u8]) -> Vec<u8> {
        let body = if route == "/v1/models" {
            serde_json::json!({
                "data": SERVED.iter().map(|id| serde_json::json!({ "id": id })).collect::<Vec<_>>()
            })
        } else {
            serde_json::json!({
                "model": SERVED[0],
                "npu": { "loaded": RESIDENT }
            })
        };
        serde_json::to_vec(&body).expect("the mock answer serializes")
    }

    /// A running status built from the mock server answer: the served ids
    /// and the resident split as the live queries read them.
    async fn status_from_mock(port: u16) -> StatusOutput {
        let client = crate::http::client().expect("the http client");
        let health = query_health(&client, port, "")
            .await
            .expect("the health answer");
        let served = query_served_models(&client, port, "")
            .await
            .expect("the served list");
        let mut output = StatusOutput::idle(port);
        output.container_status = "Up 3 hours".to_string();
        output.model = Some(ModelKey::Qwen4_35B);
        output.served_models = served_beside_main(served, health.served_model.as_deref());
        output.npu_sidecars = RESIDENT.iter().map(|id| (*id).to_string()).collect();
        output
    }

    #[test]
    fn test_search_status_enum() {
        assert_eq!(SearchStatus::Running, SearchStatus::Running);
        assert_ne!(SearchStatus::Running, SearchStatus::Stopped);
    }

    #[tokio::test]
    async fn ten_served_ids_make_ten_rows() {
        let server = MockServer::start(served_answer);
        let status = status_from_mock(server.port).await;
        let rows = status.rows_for(None);
        assert_eq!(rows.len(), SERVED.len());
        assert_eq!(
            rows.iter()
                .filter(|row| row.state == ModelRowState::Ready)
                .count(),
            1
        );
        let resident = rows
            .iter()
            .filter(|row| row.state == ModelRowState::Resident)
            .collect::<Vec<_>>();
        assert_eq!(resident.len(), RESIDENT.len());
        assert!(
            resident
                .iter()
                .all(|row| RESIDENT.contains(&row.id.as_str()))
        );
        let on_request = rows
            .iter()
            .filter(|row| row.state == ModelRowState::OnRequest)
            .collect::<Vec<_>>();
        assert_eq!(on_request.len(), SERVED.len() - 1 - RESIDENT.len());
        assert!(
            !on_request
                .iter()
                .any(|row| RESIDENT.contains(&row.id.as_str()))
        );
        let main = rows.first().expect("the main model row");
        assert_eq!(main.id, ModelKey::Qwen4_35B.to_string());
        assert_eq!(main.state, ModelRowState::Ready);
    }

    #[tokio::test]
    async fn the_added_model_row_keeps_its_source_line() {
        let server = MockServer::start(served_answer);
        let status = status_from_mock(server.port).await;
        let dir = std::path::PathBuf::from("/home/ra/models/added/thing");
        let rows = status.rows_for(Some((
            "added-thing".to_string(),
            "Added Thing".to_string(),
            dir.clone()
        )));
        assert_eq!(rows.len(), 10);
        let main = rows.first().expect("the main model row");
        assert_eq!(main.id, "added-thing");
        assert_eq!(main.label, "Added Thing");
        assert_eq!(
            main.source.as_deref(),
            Some(dir.to_str().expect("the path"))
        );
    }
}
