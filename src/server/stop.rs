// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Stop the running server.

use super::container::STOP_GRACE;
use crate::{
    cli::output::{info, ok},
    error::AppResult,
    podman::{container_rm, container_stop},
    registry::{MAIN_CONTAINER, MODEL_KEYS, models::ModelKey, resolve_shared_container_model},
    server::{
        SEARCH_CONTAINER, container_exists, container_running, model_stop_name, stop_model,
        stop_search_service
    }
};

/// The name the stop messages use for one model key.
///
/// Qwen, `Qwen27B` and `Qwen4_35B` share the `halogen-flash` container, so
/// the key the stop loop walks over can name a model the container does not
/// run. The container's checkpoint decides the name instead.
fn stop_label(key: ModelKey, container: &str) -> String {
    if container == MAIN_CONTAINER {
        resolve_shared_container_model().display_label()
    } else {
        key.display_label()
    }
}

/// The model containers, one entry per distinct container name.
///
/// Qwen, `Qwen27B` and `Qwen4_35B` share the `halogen-flash` container, so
/// the five keys collapse to the three containers that hold them.
fn model_containers() -> Vec<(ModelKey, &'static str)> {
    let mut seen: Vec<&'static str> = Vec::new();
    let mut containers = Vec::new();
    for key in MODEL_KEYS {
        let container = key.container_name();
        if !seen.contains(&container) {
            seen.push(container);
            containers.push((*key, container));
        }
    }
    containers
}

/// Stop all running Halogen Flash models.
///
/// The search service comes down once, before the model containers. Every
/// distinct container is visited once: a running container stops, the shared
/// container is removed after its stop, and a stopped container is removed.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn stop_server() -> AppResult<()> {
    if container_exists(SEARCH_CONTAINER) {
        if container_running(SEARCH_CONTAINER) {
            info("Stopping the search service...");
        }
        stop_search_service();
    }
    let mut found = false;
    let labels: Vec<String> = MODEL_KEYS.iter().map(ModelKey::display_label).collect();
    for (key, container) in model_containers() {
        if container_running(container) {
            found = true;
            let label = stop_label(key, container);
            info(&format!(
                "Stopping {}...",
                model_stop_name(container, &label)
            ));
            container_stop(container, STOP_GRACE)?;
            if container == MAIN_CONTAINER {
                info(&format!("Removing stopped {label}..."));
                container_rm(container)?;
            }
        } else if container_exists(container) {
            found = true;
            let label = stop_label(key, container);
            info(&format!("Removing stopped {label}..."));
            container_rm(container)?;
        }
    }
    if !found {
        info(&format!(
            "No running Halogen Flash found (models: {}).",
            labels.join(", ")
        ));
        return Ok(());
    }
    ok("Server stopped.");
    Ok(())
}

/// Stop every model container that runs.
///
/// The upgrade and the start flows all clear the running models the same
/// way: every key is visited, and a container that runs is stopped.
///
/// # Errors
///
/// Returns an error when a container cannot be stopped.
pub fn stop_all_model_containers() -> AppResult<()> {
    for key in MODEL_KEYS {
        if container_running(key.container_name()) {
            stop_model(key.container_name())?;
        }
    }
    Ok(())
}

/// Get all model labels for display.
#[must_use]
pub fn all_model_labels() -> Vec<String> {
    MODEL_KEYS.iter().map(|k| k.label().to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stop_label_reads_the_catalog_the_machine_holds() {
        assert_eq!(
            stop_label(ModelKey::Inkling, "halogen-inkling"),
            "Inkling-2-Mini"
        );
    }

    #[test]
    fn test_all_model_labels() {
        let labels = all_model_labels();
        assert_eq!(labels.len(), MODEL_KEYS.len());
        assert!(labels.iter().any(|i| i == "Qwen3.8-Flash-Next"));
        assert!(labels.iter().any(|i| i == "Inkling"));
        assert!(labels.iter().any(|i| i == "Flint"));
    }
}
