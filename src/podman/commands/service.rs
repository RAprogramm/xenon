// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The Halogen service the app runs: the engine container, the search
//! sidecar beside it, and what the app reads off them.

use super::{
    probe::container_env,
    teardown::{container_rm, container_stop}
};

/// The container name of the web search service.
pub const SEARCH_CONTAINER: &str = "halogen-search";

/// The engine container that runs now, when one does.
///
/// The engine containers are named `halogen-…`; the web search container
/// shares the name space but is not the engine.
///
/// # Arguments
///
/// * `states` — the containers of the machine, as `container_states` lists
///   them.
#[must_use]
pub fn running_engine_container(states: &[(String, bool)]) -> Option<&str> {
    states
        .iter()
        .find(|(name, running)| {
            *running && name.starts_with("halogen-") && name != SEARCH_CONTAINER
        })
        .map(|(name, _)| name.as_str())
}

/// Stop the search service.
pub fn stop_search_service() {
    let _ = container_stop(SEARCH_CONTAINER, 5);
    let _ = container_rm(SEARCH_CONTAINER);
}

/// Get the server version from a container's `HALOGEN_IMAGE_VERSION` env.
#[must_use]
pub fn server_version(container_name: &str) -> Option<String> {
    container_env(container_name).ok().and_then(|env| {
        for line in env {
            if let Some(version) = line.strip_prefix("HALOGEN_IMAGE_VERSION=") {
                return Some(version.to_string());
            }
        }
        None
    })
}

/// Check if a server runs without a checkpoint (NPU-only mode).
#[must_use]
pub fn server_without_checkpoint(container_name: &str) -> bool {
    container_env(container_name).is_ok_and(|env| env.iter().any(|line| line == "_hg_npu_alone=1"))
}

/// Get the model stop name (different for NPU-only vs full model).
#[must_use]
pub fn model_stop_name(container_name: &str, label: &str) -> String {
    if server_without_checkpoint(container_name) {
        "the server that runs without a model".to_string()
    } else {
        label.to_string()
    }
}
