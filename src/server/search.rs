// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The web search service sidecar of the server.

use crate::{config::Config, error::AppResult};

/// Get the search container name.
pub const HFS_SEARCH_CONTAINER: &str = "halogen-search";

/// Start the web search service once the container is up.
///
/// A freshly spawned container needs a moment, and the search service is of
/// no use while the server does not answer, so the start waits for the
/// container first. A service that still fails is reported, never passed
/// over in silence.
///
/// # Arguments
///
/// * `config` — the configuration of the machine.
/// * `container_name` — the container the search service waits for.
///
/// # Returns
///
/// The task that waits and starts.
pub fn spawn_search_when_up(config: &Config, container_name: &str) -> tokio::task::JoinHandle<()> {
    use crate::config::search::{search_configured, start_service};

    if !search_configured(config) {
        return tokio::spawn(async {});
    }

    let config = config.clone();
    let container = container_name.to_string();

    tokio::spawn(async move {
        for _ in 0..60 {
            if crate::podman::container_running(&container) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }

        if !crate::podman::container_running(&container) {
            return;
        }

        if !crate::config::search::search_dir().exists() {
            crate::cli::output::info(
                "Web search is configured but not installed. Run `xenon search install`."
            );
            return;
        }

        if let Err(error) = start_service(&config).await {
            crate::cli::output::warn(&format!(
                "xenon could not start the search service: {error}"
            ));
        }
    })
}

/// Stop search service.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn search_down() -> AppResult<()> {
    crate::podman::container_stop_and_rm(HFS_SEARCH_CONTAINER, 5)
}
