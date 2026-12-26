// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The search commands: status, install and test.

use super::{
    paths::{MIN_SEARCH_VERSION, search_container_name, search_dir},
    service::start_service,
    settings::{
        build_search_url, enable_search_in_config, is_search_configured, write_search_settings
    }
};
use crate::{
    cli::output::{info, ok, warn},
    config::{images::version_compare, source_path},
    error::{AppError, AppResult},
    http::first_model_id,
    podman::{container_states, running_engine_container, server_version}
};

/// The state of the search service on this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchState {
    /// The engine does not know about search yet, or none runs.
    Unsupported,
    /// The service runs.
    Running,
    /// The service exists but does not run.
    Stopped,
    /// The service is not set up.
    NotSetUp
}

/// The facts the search status reports, gathered once for both reports.
pub struct SearchFacts {
    /// Where the service stands.
    pub state:          SearchState,
    /// Whether the settings point the searches at the service.
    pub configured:     bool,
    /// The version the running engine reports, when an engine runs.
    pub engine_version: Option<String>
}

/// Gather the facts the search status reports.
///
/// # Errors
///
/// Returns an error when the container states cannot be read.
pub fn status_facts(config: &crate::config::Config) -> AppResult<SearchFacts> {
    let states = container_states()?;
    let engine_version = running_engine_version(&states);
    if !is_search_supported(engine_version.as_deref()) {
        return Ok(SearchFacts {
            state: SearchState::Unsupported,
            configured: is_search_configured(config),
            engine_version
        });
    }
    let container = search_container_name();
    let running = states.iter().any(|(name, up)| *up && name == container);
    let exists = states.iter().any(|(name, _)| name == container);
    let installed = search_dir().exists();
    let state = if running {
        SearchState::Running
    } else if exists || installed {
        SearchState::Stopped
    } else {
        SearchState::NotSetUp
    };
    Ok(SearchFacts {
        state,
        configured: is_search_configured(config),
        engine_version
    })
}

/// Show search service status.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn cmd_status(config: &crate::config::Config) -> AppResult<()> {
    use crate::cli::output::{field, heading, scheme};
    let facts = status_facts(config)?;
    heading(scheme(), "Search — the local web search");
    if facts.state == SearchState::Unsupported {
        match &facts.engine_version {
            Some(version) => field(
                "Halogen Flash",
                &format!("v{version} does not know about search yet")
            ),
            None => field("Halogen Flash", "not running")
        }
        info("Update it: `xenon upgrade --engine --yes`");
        return Ok(());
    }
    let service = match facts.state {
        SearchState::Running => "running",
        SearchState::Stopped => "stopped — start it: `xenon search start`",
        SearchState::NotSetUp => "not set up — set it up: `xenon search install`",
        SearchState::Unsupported => "not running"
    };
    field("Search service", service);
    let pointed = if facts.configured {
        "yes".to_string()
    } else {
        "no — run `xenon search install`".to_string()
    };
    field("Configured", &pointed);
    match &facts.engine_version {
        Some(version) => field(
            "Halogen Flash",
            &format!("v{version} — check it answers: `xenon search test`")
        ),
        None => field("Halogen Flash", "not running")
    }
    Ok(())
}

/// Install and configure search service.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn cmd_install(config: &crate::config::Config) -> AppResult<()> {
    let path = source_path();
    if !path.exists() {
        return Err(AppError::ConfigNotFound {
            path: "config.env (run `xenon init` first)".to_string()
        });
    }
    let states = container_states()?;
    let ver = running_engine_version(&states);
    if !is_search_supported(ver.as_deref()) {
        let shown = ver.unwrap_or_else(|| "unknown".to_string());
        return Err(AppError::SearchNotSupported {
            reason: format!(
                "Halogen Flash v{shown} doesn't know about search yet. Update: `xenon upgrade --engine --yes`"
            )
        });
    }
    write_search_settings()?;
    let search_url = build_search_url(config)?;
    enable_search_in_config(&path, &search_url)?;
    ok("The searches now go through the local service.");
    if ver.is_some() {
        start_service(config).await?;
        info("Restart Halogen Flash to apply: `xenon stop`, then `xenon model use`.");
    } else {
        info("Start the server: `xenon model use`, then `xenon search start`.");
    }
    Ok(())
}

/// Test search service.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn cmd_test(config: &crate::config::Config) -> AppResult<()> {
    let states = container_states()?;
    let Some(version) = running_engine_version(&states) else {
        return Err(AppError::ServerNotRunning);
    };
    if !is_search_supported(Some(&version)) {
        return Err(AppError::SearchNotSupported {
            reason: format!("Halogen Flash v{version} doesn't know about search yet")
        });
    }
    if !is_search_configured(config) {
        return Err(AppError::SearchNotSupported {
            reason: "Halogen Flash is not pointed at the service yet. Run `xenon search install`"
                .to_string()
        });
    }
    if !states
        .iter()
        .any(|(name, up)| *up && name == search_container_name())
    {
        return Err(AppError::SearchNotSupported {
            reason: "The search service is stopped. Run `xenon search start`.".to_string()
        });
    }
    let port = config.server_port();
    let api_key = config.api_key_or_empty();
    let model = fetch_first_model_id(port, &api_key).await?;
    let client = reqwest::Client::new();
    let url = format!("http://127.0.0.1:{port}/v1/messages");
    let response = client
        .post(&url)
        .header("Authorization", format!("Bearer {api_key}"))
        .header("anthropic-version", "2023-06-01")
        .header("content-type", "application/json")
        .json(&serde_json::json!({
            "model": model,
            "max_tokens": 200,
            "tools": [{"type": "web_search_20250305", "name": "WebSearch"}],
            "messages": [{"role": "user", "content": "Use WebSearch to find the title of https://duckduckgo.com. Answer in one line."}]
        }))
        .send()
        .await?;
    if !response.status().is_success() {
        return Err(AppError::NetworkError {
            message: format!("Search request failed: {}", response.status())
        });
    }
    let json: serde_json::Value = response.json().await?;
    if let Some(content) = json.get("content").and_then(|c| c.as_array()) {
        for item in content {
            if item.get("type").and_then(|t| t.as_str()) == Some("web_search_tool_result")
                && let Some(c) = item.get("content")
            {
                if let Some(err) = c.get("error_code") {
                    if err.as_str() == Some("unavailable") {
                        warn(
                            "The search service did not answer. Start it: `xenon search start` — the server queries it on every search, so no restart is needed."
                        );
                        return Ok(());
                    }
                    warn(&format!("The search failed: {err}"));
                    return Ok(());
                }
                if let Some(entries) = c.as_array() {
                    let found = entries
                        .iter()
                        .filter(|entry| {
                            entry.get("type").and_then(|t| t.as_str()) == Some("web_search_result")
                        })
                        .count();
                    ok(&format!("The search works: {found} results."));
                    return Ok(());
                }
                if let Some(c) = c.as_str() {
                    ok(&format!(
                        "The search works: {} lines of results.",
                        c.lines().count()
                    ));
                    return Ok(());
                }
            }
        }
    }
    warn("The server ran no search.");
    Ok(())
}

/// The version the running engine reports, when an engine runs.
fn running_engine_version(states: &[(String, bool)]) -> Option<String> {
    running_engine_container(states).and_then(server_version)
}

/// Whether the engine knows about the search service.
fn is_search_supported(version: Option<&str>) -> bool {
    version.is_some_and(|value| {
        version_compare(value, MIN_SEARCH_VERSION) != std::cmp::Ordering::Less
    })
}

async fn fetch_first_model_id(port: u16, api_key: &str) -> AppResult<String> {
    first_model_id(port, api_key)
        .await?
        .ok_or_else(|| AppError::NetworkError {
            message: "No model found".to_string()
        })
}
