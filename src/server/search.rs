// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The web search service sidecar of the server.

use std::time::{Duration, Instant};

use crate::{
    cli::output::{info, warn},
    config::{Config, search::search_dir},
    podman::{container_running_async, stop_search_service},
    server::{ready_timeout, server_answers}
};

/// The pause between two checks of the server state.
const UP_POLL: Duration = Duration::from_secs(1);

/// Start the web search service once the server answers.
///
/// A server that has not answered yet can still fail while it starts, and its
/// container can be removed while the search service joins its network. Waiting
/// for the port to answer keeps the search service out of that race. A service
/// that still fails is reported, never passed over in silence.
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
        if !search_dir().exists() {
            info("Web search is configured but not installed. Run `xenon search install`.");
            return;
        }
        if !server_is_up(&config, &container).await {
            return;
        }
        if let Err(error) = start_service(&config).await {
            warn(&format!(
                "xenon could not start the search service: {error}"
            ));
        }
    })
}

/// Whether the named container runs and the server serves its port.
///
/// The wait lasts as long as the start's own readiness wait, so a slow load
/// still gets the search service once the server answers.
async fn server_is_up(config: &Config, container: &str) -> bool {
    let port = config.server_port();
    let api_key = config.api_key_or_empty();
    let deadline = Instant::now() + ready_timeout();
    loop {
        if container_running_async(container).await.unwrap_or(false)
            && server_answers(port, &api_key).await.unwrap_or(false)
        {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(UP_POLL).await;
    }
}

/// Stop search service.
pub fn search_down() {
    stop_search_service();
}
