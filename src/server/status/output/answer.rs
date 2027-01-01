// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>

// SPDX-License-Identifier: MIT

//! The answer the CLI prints: the state it holds and the ways it is built
//! from a running server, a stopped one, or the models alone.

use serde::Serialize;

use super::row::{SearchStatus, image_update_hint};
use crate::{
    config::{Config, images::image_version_local, search::search_port_for},
    error::{AppError, AppResult},
    http::client,
    podman::server_version,
    registry::{model_dir, models::ModelKey, upstream::EngineUpdate},
    server::{
        metrics::record,
        running_model_key_async, server_without_checkpoint,
        status::query::{
            MetricsResponse, container_status, query_health, query_metrics, query_npu_served,
            query_slot_state, search_status
        }
    },
    weights::{
        PackageKind, RefusedField, freshness_for, loom_package_dir, loom_package_kind,
        loom_package_name, package_refusals
    }
};

/// One engine parameter compared between what the server runs now and what
/// the next start runs with.
///
/// The running value is the engine's own statement from `/health`; the next
/// start value is the setting the configuration pins. A parameter the
/// configuration leaves unset carries `next_start: None` — the engine picks
/// the default at the next start, and no comparison can be made from here.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ParamDrift {
    /// The value the engine reports right now.
    pub running:    Option<u64>,
    /// The value the settings pin for the next start, `None` when the
    /// setting is unset.
    pub next_start: Option<u64>,
    /// Whether both are known and differ: a restart would not leave this
    /// parameter as it runs now.
    pub drift:      bool
}

/// The engine parameters the status compares, running against next start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ParamDrifts {
    /// `HALOGEN_CTX` against the context the engine started with.
    pub context:           ParamDrift,
    /// `HALOGEN_KV_SLOTS` against the slots the engine serves.
    pub slots:             ParamDrift,
    /// `HALOGEN_KV_POOL_POSITIONS` against the pool the engine holds.
    pub kv_pool_positions: ParamDrift
}

/// Compare a running value against the value the next start runs with.
///
/// Drift is true only when both are known and differ; an unset setting names
/// no next start, so it never claims a drift.
#[must_use]
pub const fn compare_param(running: Option<u64>, next_start: Option<u64>) -> ParamDrift {
    ParamDrift {
        running,
        next_start,
        drift: matches!((running, next_start), (Some(running), Some(next)) if running != next)
    }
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
    /// Whether the engine version matches the API version, as `/health`
    /// states it; `None` when the health answers no version block.
    pub version_match:          Option<bool>,
    /// The kind of the Loom program package the checkpoint names, read
    /// from the package's own manifest; `None` when the checkpoint names
    /// no package.
    pub loom_kind:              Option<PackageKind>,
    /// The id the Loom package serves under: the configured
    /// `HALOGEN_MODEL_ID` override first, the manifest's own `model.id`
    /// next, the folder's name last — the order the server's start script
    /// reads; `None` when the checkpoint names no package.
    pub loom_name:              Option<String>,
    /// The request fields the Loom program package refuses, derived from
    /// the package's own artifacts; `None` for no package, a package of
    /// another kind, or token mode.
    pub loom_refusals:          Option<Vec<RefusedField>>,
    pub npu_sidecars:           Vec<String>,
    /// Every id the engine serves on the NPU, as `/health` names them.
    pub npu_served:             Vec<String>,
    pub weights_freshness:      Option<String>,
    pub update_hint:            Option<EngineUpdate>,
    pub search_status:          SearchStatus,
    /// The engine parameters compared between the running server and the
    /// next start, each with its drift.
    pub param_drift:            ParamDrifts,
    /// Whether Podman's container state disagrees with the answering engine.
    pub container_state_drift:  bool
}

/// The container status string when Podman's state and the live engine
/// disagree.
///
/// An empty `podman ps` answer beside a live server means Podman's state is
/// stale. The status keeps the server running and names the disagreement, so
/// the widget and the terminal carry the same fact.
///
/// # Arguments
///
/// * `status` — the status `podman ps` returned for the container.
///
/// # Returns
///
/// The status to show and whether Podman's state drifted from the engine.
#[must_use]
pub fn container_status_with_drift(status: String) -> (String, bool) {
    if status.is_empty() {
        ("running (podman state out of sync)".to_string(), true)
    } else {
        (status, false)
    }
}

/// Whether the engine answers its own `/health` at this moment.
///
/// An empty Podman status reads as drift only while the engine still runs: a
/// model that stopped between the discovery and this query fails the check,
/// and the report keeps the stopped result instead of naming a dead engine as
/// running.
///
/// # Arguments
///
/// * `port` — the port the engine answers on.
/// * `api_key` — the key the routes read.
async fn engine_answers(port: u16, api_key: &str) -> bool {
    let Ok(client) = client() else {
        return false;
    };
    query_health(&client, port, api_key).await.is_ok()
}

/// The status of a server that runs the NPU models alone.
pub fn npu_only_status(
    key: ModelKey,
    status: &str,
    port: u16,
    served: Vec<String>,
    sidecars: Vec<String>
) -> StatusOutput {
    let mut output = StatusOutput::idle(port);
    output.model = Some(key);
    output.container_status = format!("NPU-only ({status})");
    output.npu_served = served;
    output.npu_sidecars = sidecars;
    output
}

/// The status of a server that runs the full model.
pub async fn running_status(
    config: &Config,
    key: ModelKey,
    status: String,
    port: u16,
    api_key: &str
) -> AppResult<StatusOutput> {
    let client = client()?;
    let (health, metrics, slots, served_answer) = tokio::join!(
        query_health(&client, port, api_key),
        query_metrics(&client, port, api_key),
        query_slot_state(&client, port, api_key),
        query_npu_served(&client, port, api_key)
    );
    let health = health.unwrap_or_default();
    let metrics = metrics.unwrap_or_default();
    let slots = slots.unwrap_or_default();
    let (served, sidecars) = served_answer.unwrap_or_default();
    let name = key.container_name();
    let version = tokio::task::spawn_blocking(move || server_version(name))
        .await
        .ok()
        .flatten();
    let mut output = StatusOutput::idle(port);
    output.model = Some(key);
    output.container_status = status;
    output.version = version;
    output.context = health.context;
    output.context_used_positions = slots.context_used;
    output.vision = health.vision;
    output.slots = health.slots;
    output.in_flight = slots.processing;
    output.queued = health.queued;
    output.metrics = metrics;
    output.drafter = health.drafter;
    output.kv_cache_type = health.kv_cache_type;
    output.kv_pool_positions = health.kv_pool_positions;
    output.version_match = health.version_match;
    output.npu_sidecars = sidecars;
    output.npu_served = served;
    output.param_drift = ParamDrifts {
        context:           compare_param(health.context, config.halogen_ctx),
        slots:             compare_param(
            health.slots.map(u64::from),
            config.halogen_kv_slots.map(u64::from)
        ),
        kv_pool_positions: compare_param(
            health.kv_pool_positions,
            config.halogen_kv_pool_positions
        )
    };
    output.weights_freshness = freshness_for(config, key, &model_dir(key, config))?;
    Ok(output)
}

/// The status of a machine where no model runs.
pub fn stopped_status(port: u16) -> StatusOutput {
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
pub fn stopped_report(
    config: &Config,
    port: u16,
    installed_version: Option<String>
) -> StatusOutput {
    let mut output = stopped_status(port);
    output.version = installed_version;
    output.update_hint = image_update_hint(config);
    output
}

/// The status of a server that answers without any model loaded.
pub fn bare_server_status(port: u16, status: &str) -> StatusOutput {
    let mut output = StatusOutput::idle(port);
    output.container_status = format!("running without a model ({status})");
    output
}

/// The kind of the Loom program package the checkpoint names, when it
/// names one.
///
/// The kind is the package's own, read from its manifest: the server runs
/// the program the manifest names, so the manifest names the kind the
/// routes answer.
#[must_use]
fn configured_package_kind(config: &Config) -> Option<PackageKind> {
    loom_package_dir(config).and_then(|dir| loom_package_kind(&dir))
}

/// The id the configured package serves under, in the order the server's
/// start script reads: the configured override first, the manifest's own
/// `model.id` next, the folder's name last.
#[must_use]
fn configured_package_name(config: &Config) -> Option<String> {
    loom_package_dir(config).map(|dir| loom_package_name(config, &dir))
}

/// The request fields the configured package refuses, when it names a text
/// program outside token mode.
///
/// The refusals live on the chat routes: a package of another kind does not
/// answer them, and `HALOGEN_LOOM_MODE=token` keeps halogen's own path,
/// where the fields are halogen's to serve.
#[must_use]
fn configured_package_refusals(config: &Config) -> Option<Vec<RefusedField>> {
    if config.halogen_loom_mode.as_deref() == Some("token") {
        return None;
    }
    let dir = loom_package_dir(config)?;
    (loom_package_kind(&dir) == Some(PackageKind::Text)).then(|| package_refusals(&dir, config))
}

/// Get server status.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn server_status(config: &Config) -> AppResult<StatusOutput> {
    let port = config.server_port();
    let api_key = config.api_key_or_empty();
    let image = config.halogen_image.clone();
    let installed_version = tokio::task::spawn_blocking(move || {
        image
            .as_deref()
            .and_then(|image| image_version_local(image).ok())
    })
    .await
    .ok()
    .flatten();
    let search = search_status(search_port_for(port)?).await;
    let loom_kind = configured_package_kind(config);
    let loom_name = configured_package_name(config);
    let loom_refusals = configured_package_refusals(config);
    let Some(key) = running_model_key_async().await? else {
        let mut output = stopped_report(config, port, installed_version);
        output.search_status = search;
        output.loom_kind = loom_kind;
        output.loom_name = loom_name;
        output.loom_refusals = loom_refusals;
        return Ok(output);
    };
    let container = key.container_name();
    let (status, drift) = container_status_with_drift(container_status(container).await?);
    if drift && !engine_answers(port, &api_key).await {
        let mut output = stopped_report(config, port, installed_version);
        output.search_status = search;
        output.loom_kind = loom_kind;
        output.loom_name = loom_name;
        output.loom_refusals = loom_refusals;
        return Ok(output);
    }
    let alone = tokio::task::spawn_blocking(move || server_without_checkpoint(container))
        .await
        .map_err(|error| AppError::Generic {
            message: format!("the checkpoint check failed: {error}")
        })?;
    if alone {
        let client = client()?;
        let (served, sidecars) = query_npu_served(&client, port, &api_key)
            .await
            .unwrap_or_default();
        let mut output = if served.is_empty() && sidecars.is_empty() {
            bare_server_status(port, &status)
        } else {
            npu_only_status(key, &status, port, served, sidecars)
        };
        output.version = installed_version;
        output.update_hint = image_update_hint(config);
        output.search_status = search;
        output.loom_kind = loom_kind;
        output.loom_name = loom_name;
        output.loom_refusals = loom_refusals;
        output.container_state_drift = drift;
        record(&output);
        return Ok(output);
    }
    let mut output = running_status(config, key, status, port, &api_key).await?;
    output.update_hint = image_update_hint(config);
    output.search_status = search;
    output.loom_kind = loom_kind;
    output.loom_name = loom_name;
    output.loom_refusals = loom_refusals;
    output.container_state_drift = drift;
    record(&output);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_podman_status_next_to_a_live_engine_names_the_drift() {
        let (status, drift) = container_status_with_drift(String::new());
        assert!(drift);
        assert!(status.contains("out of sync"));
        let mut output = StatusOutput::idle(8731);
        output.container_status = status;
        assert!(output.is_running());
    }

    #[test]
    fn a_podman_status_needs_no_drift_note() {
        let (status, drift) = container_status_with_drift("Up 3 hours".to_string());
        assert!(!drift);
        assert_eq!(status, "Up 3 hours");
    }

    #[test]
    fn a_stopped_status_is_not_turned_into_drift() {
        let (status, drift) = container_status_with_drift("not running".to_string());
        assert!(!drift);
        assert_eq!(status, "not running");
    }
}
