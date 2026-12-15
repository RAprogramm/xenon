// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Stop the running server.

use crate::{
    cli::output::{info, ok},
    error::{AppError, AppResult},
    registry::{MAIN_CONTAINER, MODEL_KEYS, models::ModelKey},
    server::{
        HFS_SEARCH_CONTAINER, container_exists, container_running, model_stop_name, stop_model,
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
        crate::registry::resolve_shared_container_model()
            .label()
            .to_string()
    } else {
        key.label().to_string()
    }
}

/// Stop all running Halogen Flash models.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn stop_server() -> AppResult<()> {
    if container_exists(HFS_SEARCH_CONTAINER) {
        if container_running(HFS_SEARCH_CONTAINER) {
            info("Stopping the search service...");
        }
        stop_search_service();
    }

    let mut found = false;
    let mut labels = Vec::new();

    for key in MODEL_KEYS {
        labels.push(key.label().to_string());
        let container = key.container_name();

        if container_running(container) {
            found = true;
            let label = stop_label(*key, container);
            info(&format!(
                "Stopping {}...",
                model_stop_name(container, &label)
            ));
            stop_model(container)?;
        } else if container_exists(container) {
            found = true;
            let label = stop_label(*key, container);
            info(&format!("Removing stopped {label}..."));
            let output = std::process::Command::new("podman")
                .args(["rm", container])
                .output()?;
            if !output.status.success() {
                return Err(AppError::PodmanError {
                    command: "podman rm".to_string(),
                    message: String::from_utf8_lossy(&output.stderr).to_string()
                });
            }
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
    crate::notify::notify("Halogen Flash", "Server stopped.");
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
    fn test_all_model_labels() {
        let labels = all_model_labels();
        assert_eq!(labels.len(), MODEL_KEYS.len());
        assert!(labels.iter().any(|i| i == "Qwen3.8-Flash-Next"));
        assert!(labels.iter().any(|i| i == "Inkling"));
        assert!(labels.iter().any(|i| i == "Flint"));
    }
}
