// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The search commands: status, install and test.

use super::{
    paths::{MIN_SEARCH_VERSION, SEARCH_CONTAINER, search_container_name, search_dir},
    service::{container_exists, is_container_running, start_service},
    settings::{
        build_search_url, enable_search_in_config, is_search_configured, write_search_settings
    }
};
use crate::error::{AppError, AppResult};

/// Show search service status.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn cmd_status(config: &crate::config::Config) -> AppResult<()> {
    use crate::cli::output::{field, heading, scheme};

    let ver = get_server_version().await;

    heading(scheme(), "Search — the local web search");

    if !is_search_supported(ver.as_deref()) {
        match &ver {
            Some(version) => field(
                "Halogen Flash",
                &format!("v{version} does not know about search yet")
            ),
            None => field("Halogen Flash", "not running")
        }
        crate::cli::output::info("Update it: `xenon upgrade --engine --yes`");
        return Ok(());
    }

    let container = search_container_name();
    let running = is_container_running(container).await?;
    let exists = container_exists(container).await?;
    let installed = search_dir().exists();

    let service = if running {
        "running".to_string()
    } else if exists || installed {
        "stopped — start it: `xenon search start`".to_string()
    } else {
        "not set up — set it up: `xenon search install`".to_string()
    };
    field("Search service", &service);

    let pointed = if is_search_configured(config) {
        "yes".to_string()
    } else {
        "no — run `xenon search install`".to_string()
    };
    field("Configured", &pointed);

    match &ver {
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
    let local = std::path::PathBuf::from("config.env");
    let fallback = crate::config::config_fallback_path();
    let path = if local.exists() { &local } else { &fallback };
    if !path.exists() {
        return Err(AppError::ConfigNotFound {
            path: "config.env (run `xenon init` first)".to_string()
        });
    }

    let ver = get_server_version().await;
    if !is_search_supported(ver.as_deref()) {
        let shown = ver.unwrap_or_else(|| "unknown".to_string());
        return Err(AppError::SearchNotSupported {
            reason: format!(
                "Halogen Flash v{shown} doesn't know about search yet. Update: `xenon upgrade --engine --yes`"
            )
        });
    }

    write_search_settings()?;

    let search_url = build_search_url(config);
    enable_search_in_config(path, &search_url)?;

    crate::cli::output::ok("The searches now go through the local service.");

    if get_server_version().await.is_some() {
        start_service(config).await?;
        crate::cli::output::info(
            "Restart Halogen Flash to apply: `xenon stop`, then `xenon model use`."
        );
    } else {
        crate::cli::output::info(
            "Start the server: `xenon model use`, then `xenon search start`."
        );
    }

    Ok(())
}

/// Test search service.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn cmd_test(config: &crate::config::Config) -> AppResult<()> {
    let ver = get_server_version().await;
    let Some(version) = ver else {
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

    if !is_container_running(search_container_name()).await? {
        return Err(AppError::SearchNotSupported {
            reason: "The search service is stopped. Run `xenon search start`.".to_string()
        });
    }

    let port = config.server_port();
    let api_key = std::env::var("HALOGEN_API_KEY").unwrap_or_default();
    let model = get_first_model(port, &api_key).await?;

    let client = reqwest::Client::new();
    let url = format!("http://127.0.0.1:{port}/v1/messages");
    let response = client.post(&url)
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
                        crate::cli::output::warn(
                            "The search service did not answer. Start it: `xenon search start` — the server queries it on every search, so no restart is needed."
                        );
                        return Ok(());
                    }
                    crate::cli::output::warn(&format!("The search failed: {err}"));
                    return Ok(());
                }
                if let Some(entries) = c.as_array() {
                    let found = entries
                        .iter()
                        .filter(|entry| {
                            entry.get("type").and_then(|t| t.as_str()) == Some("web_search_result")
                        })
                        .count();
                    crate::cli::output::ok(&format!("The search works: {found} results."));
                    return Ok(());
                }
                if let Some(c) = c.as_str() {
                    crate::cli::output::ok(&format!(
                        "The search works: {} lines of results.",
                        c.lines().count()
                    ));
                    return Ok(());
                }
            }
        }
    }

    crate::cli::output::warn("The server ran no search.");
    Ok(())
}

async fn get_server_version() -> Option<String> {
    let output = tokio::process::Command::new("podman")
        .args(["ps", "--format", "{{.Names}}"])
        .output()
        .await
        .ok()?;

    let names = String::from_utf8_lossy(&output.stdout);
    for name in names.lines() {
        if name.starts_with("halogen-") && name != SEARCH_CONTAINER {
            let output = tokio::process::Command::new("podman")
                .args([
                    "inspect",
                    name,
                    "--format",
                    "{{range .Config.Env}}{{println .}}{{end}}"
                ])
                .output()
                .await
                .ok()?;
            let env = String::from_utf8_lossy(&output.stdout);
            for line in env.lines() {
                if let Some(version) = line.strip_prefix("HALOGEN_IMAGE_VERSION=") {
                    return Some(version.to_string());
                }
            }
        }
    }
    None
}

fn is_search_supported(version: Option<&str>) -> bool {
    version.is_some_and(|value| {
        let parts: Vec<u32> = value
            .split('.')
            .filter_map(|part| part.parse().ok())
            .collect();
        let min_parts: Vec<u32> = MIN_SEARCH_VERSION
            .split('.')
            .filter_map(|part| part.parse().ok())
            .collect();
        parts.len() >= 2
            && min_parts.len() >= 2
            && (parts[0] > min_parts[0] || (parts[0] == min_parts[0] && parts[1] >= min_parts[1]))
    })
}

async fn get_first_model(port: u16, api_key: &str) -> AppResult<String> {
    let client = reqwest::Client::new();
    let url = format!("http://127.0.0.1:{port}/v1/models");
    let response = client
        .get(&url)
        .header("Authorization", format!("Bearer {api_key}"))
        .send()
        .await?;

    if !response.status().is_success() {
        return Err(AppError::NetworkError {
            message: format!("Failed to get models: {}", response.status())
        });
    }

    let json: serde_json::Value = response.json().await?;
    let model = json
        .get("data")
        .and_then(|d| d.as_array())
        .and_then(|a| a.first())
        .and_then(|m| m.get("id"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::NetworkError {
            message: "No model found".to_string()
        })?;

    Ok(model.to_string())
}
