// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Stop the running server.

use crate::cli::output::{info, ok};
use crate::error::{AppError, AppResult};
use crate::registry::MODEL_KEYS;
use crate::server::{
    HFS_SEARCH_CONTAINER, container_exists, container_running, model_stop_name, stop_model,
    stop_search_service,
};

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
            let label = key.label().to_string();
            info(&format!(
                "Stopping {}...",
                model_stop_name(container, &label)
            ));
            stop_model(container)?;
        } else if container_exists(container) {
            found = true;
            let label = key.label().to_string();
            info(&format!("Removing stopped {label}..."));
            let output = std::process::Command::new("podman")
                .args(["rm", container])
                .output()?;
            if !output.status.success() {
                return Err(AppError::PodmanError {
                    command: "podman rm".to_string(),
                    message: String::from_utf8_lossy(&output.stderr).to_string(),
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

    ok("Stopped.");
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
        assert!(labels.contains(&"Qwen3.8-Flash-Next".to_string()));
        assert!(labels.contains(&"Inkling".to_string()));
        assert!(labels.contains(&"Flint".to_string()));
    }
}
