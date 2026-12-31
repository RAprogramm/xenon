// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The status answer the CLI builds and prints.

use crate::{
    registry::{models::ModelKey, npu::model_size_bytes, running_added_model},
    server::{
        last_used_model,
        status::query::{MetricsResponse, ServiceMemory, container_memory}
    }
};
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        http::client,
        registry::models::ModelKey,
        server::status::query::{ServiceMemory, query_npu_served},
        testing::mock_server::MockServer
    };

    /// The main model the engine answers with.
    const MAIN: &str = "halogen-qwen4-35b-a3b";

    /// The models the engine serves on the NPU, as `/health` names them.
    const SERVED: [&str; 9] = [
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

    /// The mock server answer: `/health` names the main model, the models
    /// it serves on the NPU, and the resident part of them.
    fn served_answer(route: &str, _body: &[u8]) -> Vec<u8> {
        let body = serde_json::json!({
            "model": MAIN,
            "npu": { "status": "ok", "models": SERVED, "loaded": RESIDENT }
        });
        let _ = route;
        serde_json::to_vec(&body).expect("the mock answer serializes")
    }

    /// A running status built from the mock server answer: the served ids
    /// and the resident split as the live queries read them.
    async fn status_from_mock(port: u16) -> StatusOutput {
        let client = client().expect("the http client");
        let (served, residents) = query_npu_served(&client, port, "")
            .await
            .expect("the served answer");
        let mut output = StatusOutput::idle(port);
        output.container_status = "Up 3 hours".to_string();
        output.model = Some(ModelKey::Qwen4_35B);
        output.npu_served = served;
        output.npu_sidecars = residents;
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
        assert_eq!(rows.len(), SERVED.len() + 1);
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
        assert_eq!(on_request.len(), SERVED.len() - RESIDENT.len());
        assert!(
            !on_request
                .iter()
                .any(|row| RESIDENT.contains(&row.id.as_str()))
        );
        let main = rows.first().expect("the main model row");
        assert_eq!(main.id, ModelKey::Qwen4_35B.to_string());
        assert_eq!(main.state, ModelRowState::Ready);
        assert_eq!(main.stop_command, "xenon stop");
    }

    #[test]
    fn an_npu_only_status_keeps_the_whole_served_list() {
        let mut status = StatusOutput::idle(8731);
        status.model = Some(ModelKey::Qwen4_35B);
        status.container_status = "NPU-only (Up 2 hours)".to_string();
        status.npu_served = SERVED.iter().map(|id| (*id).to_string()).collect();
        status.npu_sidecars = RESIDENT.iter().map(|id| (*id).to_string()).collect();
        let rows = status.rows_for(None);
        assert_eq!(rows.len(), SERVED.len());
        assert!(
            !rows
                .iter()
                .any(|row| row.id == ModelKey::Qwen4_35B.to_string())
        );
        let residents = rows
            .iter()
            .filter(|row| row.state == ModelRowState::Resident)
            .count();
        assert_eq!(residents, RESIDENT.len());
        let on_request = rows
            .iter()
            .filter(|row| row.state == ModelRowState::OnRequest)
            .count();
        assert_eq!(on_request, SERVED.len() - RESIDENT.len());
    }

    #[test]
    fn npu_rows_offer_no_config_rewriting_stop() {
        let mut status = StatusOutput::idle(8731);
        status.container_status = "Up 3 hours".to_string();
        status.model = Some(ModelKey::Qwen4_35B);
        status.npu_served = SERVED.iter().map(|id| (*id).to_string()).collect();
        status.npu_sidecars = RESIDENT.iter().map(|id| (*id).to_string()).collect();
        let rows = status.rows_for(None);
        assert_eq!(
            rows.first().expect("the main row").stop_command,
            "xenon stop"
        );
        assert!(
            rows.iter().skip(1).all(|row| row.stop_command == "—"),
            "only the main model has a stop command"
        );
    }

    #[test]
    fn a_bare_server_carries_no_rows() {
        let mut status = StatusOutput::idle(8731);
        status.container_status = "running without a model (Up 1 minute)".to_string();
        assert!(status.rows_for(None).is_empty());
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

    #[test]
    fn the_added_model_names_the_running_model() {
        let dir = std::path::PathBuf::from("/home/ra/models/added/thing");
        let added = ("added-thing".to_string(), "Added Thing".to_string(), dir);
        assert_eq!(
            main_model_names(ModelKey::Qwen4_35B, Some(&added)),
            ("added-thing".to_string(), "Added Thing".to_string())
        );
    }

    #[test]
    fn the_key_names_the_running_model_when_none_was_added() {
        assert_eq!(
            main_model_names(ModelKey::Qwen4_35B, None),
            ("qwen4-35b".to_string(), "Qwen4-35B-A3B".to_string())
        );
    }

    #[test]
    fn the_catalog_label_names_the_running_model_when_none_was_added() {
        assert_eq!(
            main_model_names(ModelKey::Inkling, None),
            ("inkling".to_string(), "Inkling-2-Mini".to_string())
        );
    }

    #[test]
    fn a_status_without_a_model_carries_no_label() {
        let mut status = StatusOutput::idle(8731);
        status.container_status = "Up 3 hours".to_string();
        assert_eq!(status.model_label(), "");
    }

    #[test]
    fn a_failed_container_read_marks_the_main_row_unreadable() {
        let memory = ServiceMemory {
            failed: true,
            ..ServiceMemory::default()
        };
        assert_eq!(main_row_memory(&memory), RowMemory::Unreadable);
    }

    #[test]
    fn engine_kibibytes_become_main_row_bytes() {
        let memory = ServiceMemory {
            engine: Some(1024),
            ..ServiceMemory::default()
        };
        assert_eq!(main_row_memory(&memory), RowMemory::Bytes(1_048_576));
    }

    #[test]
    fn a_read_without_the_engine_process_stays_unknown() {
        let memory = ServiceMemory::default();
        assert_eq!(main_row_memory(&memory), RowMemory::Unknown);
    }

    #[test]
    fn a_loom_cache_names_the_program() {
        let mut output = StatusOutput::idle(8731);
        assert!(!output.serving_loom());
        output.kv_cache_type = Some("loom".to_string());
        assert!(output.serving_loom());
        output.kv_cache_type = Some("bf16".to_string());
        assert!(!output.serving_loom());
    }

    #[test]
    fn the_version_names_the_engine_until_the_health_says_otherwise() {
        let mut output = StatusOutput::idle(8731);
        output.version = Some("0.25.0".to_string());
        assert!(
            output.version_names_the_engine(),
            "a health that answers no version block leaves the claim as it was"
        );
        output.version_match = Some(true);
        assert!(output.version_names_the_engine());
        output.version_match = Some(false);
        assert!(
            !output.version_names_the_engine(),
            "a false match claims no match"
        );
        output.version_match = Some(true);
        output.kv_cache_type = Some("loom".to_string());
        assert!(
            !output.version_names_the_engine(),
            "a Loom program runs on the package's own runtime"
        );
    }
}

impl StatusOutput {
    /// Whether the server container runs at all.
    ///
    /// An empty status means the container was gone by the time its status was
    /// read, which is a server that does not run.
    #[must_use]
    pub fn is_running(&self) -> bool {
        !self.container_status.is_empty() && !self.container_status.starts_with("not running")
    }

    /// Whether the server runs a Loom program: `/health` names its cache
    /// `loom`, and the pool it reports is the program's own, not a halogen
    /// checkpoint's.
    #[must_use]
    pub fn serving_loom(&self) -> bool {
        self.kv_cache_type.as_deref() == Some("loom")
    }

    /// Whether the version the status carries names the engine that runs.
    ///
    /// The version comes from the image the container runs. A Loom program
    /// runs on the package's own Loom runtime, and `/health` says the engine
    /// does not match the API when `version.match` is false: then the image
    /// version is not the engine version, and no surface may present it as
    /// one.
    #[must_use]
    pub fn version_names_the_engine(&self) -> bool {
        !self.serving_loom() && self.version_match != Some(false)
    }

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
            version_match: None,
            loom_kind: None,
            loom_name: None,
            loom_refusals: None,
            npu_sidecars: Vec::new(),
            npu_served: Vec::new(),
            weights_freshness: None,
            update_hint: None,
            search_status: SearchStatus::default(),
            param_drift: ParamDrifts::default(),
            container_state_drift: false
        }
    }

    /// The name the terminal shows for the model that runs, read the same
    /// way the models table reads its first row. Empty when no model runs.
    ///
    /// The widget document writes it, so the bar item and the panel name
    /// the model exactly as `xenon status` does.
    #[must_use]
    pub fn model_label(&self) -> String {
        let Some(key) = self.model.filter(|_| self.is_running()) else {
            return String::new();
        };
        main_model_names(key, running_added_model().as_ref()).1
    }

    /// The model rows: the main model and every model the server serves.
    ///
    /// The rows stay empty when the server does not run or names no model.
    /// Each served id gets a row that says whether the engine holds it in
    /// memory or loads it on the first request. An NPU-only status carries
    /// no row of its own, only its sidecars.
    #[must_use]
    pub fn model_rows(&self) -> Vec<ModelRow> {
        self.rows_for(running_added_model())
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
        if !npu_only {
            let memory = container_memory(key.container_name());
            let (id, label) = main_model_names(key, added.as_ref());
            let source = added.map(|(_, _, dir)| dir.display().to_string());
            rows.push(ModelRow {
                id,
                label,
                state: ModelRowState::Ready,
                memory: main_row_memory(&memory),
                stop_command: "xenon stop".to_string(),
                source
            });
        }
        for id in &self.npu_sidecars {
            rows.push(ModelRow {
                id:           id.clone(),
                label:        id.clone(),
                state:        ModelRowState::Resident,
                memory:       model_size_bytes(id).map_or(RowMemory::Unknown, RowMemory::Bytes),
                stop_command: "—".to_string(),
                source:       None
            });
        }
        for id in &self.npu_served {
            if self.npu_sidecars.contains(id) {
                continue;
            }
            rows.push(ModelRow {
                id:           id.clone(),
                label:        id.clone(),
                state:        ModelRowState::OnRequest,
                memory:       model_size_bytes(id).map_or(RowMemory::Unknown, RowMemory::Bytes),
                stop_command: "—".to_string(),
                source:       None
            });
        }
        rows
    }
}

/// The id and the label of the model that runs: the added model's own when
/// the machine runs one it was handed, the key's display label otherwise.
fn main_model_names(
    key: ModelKey,
    added: Option<&(String, String, std::path::PathBuf)>
) -> (String, String) {
    match added {
        Some((id, label, _)) => (id.clone(), label.clone()),
        None => (key.to_string(), key.display_label())
    }
}

/// The memory the main-model row carries: a failed read is marked, the
/// engine memory becomes bytes, and a read without the engine process
/// stays unknown.
fn main_row_memory(memory: &ServiceMemory) -> RowMemory {
    if memory.failed {
        return RowMemory::Unreadable;
    }
    memory.engine.map_or(RowMemory::Unknown, |kib| {
        RowMemory::Bytes(kib.saturating_mul(1024))
    })
}

mod answer;
mod row;

pub use answer::{ParamDrift, ParamDrifts, StatusOutput, compare_param, server_status};
pub use row::{ModelRow, ModelRowState, RowMemory, SearchStatus};
