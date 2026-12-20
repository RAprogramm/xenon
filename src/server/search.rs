// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The web search service sidecar of the server.

use crate::{
    cli::output::{info, warn},
    config::{Config, search::search_dir},
    podman::{container_running, stop_search_service}
};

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
    use crate::config::search::{is_search_configured, start_service};
    if !is_search_configured(config) {
        return tokio::spawn(async {});
    }
    let config = config.clone();
    let container = container_name.to_string();
    tokio::spawn(async move {
        for _ in 0..60 {
            if container_running(&container) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
        if !container_running(&container) {
            return;
        }
        if !search_dir().exists() {
            info("Web search is configured but not installed. Run `xenon search install`.");
            return;
        }
        if let Err(error) = start_service(&config).await {
            warn(&format!(
                "xenon could not start the search service: {error}"
            ));
        }
    })
}

/// Stop search service.
pub fn search_down() {
    stop_search_service();
}
