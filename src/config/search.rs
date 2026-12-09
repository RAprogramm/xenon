// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Search service (`SearXNG`) configuration and settings management.

use crate::error::{AppError, AppResult};
use std::path::{Path, PathBuf};
use tokio::process::Command;

const SEARCH_DIR_NAME: &str = "search";
const SETTINGS_FILE: &str = "settings.yml";
const SECRET_FILE: &str = ".search-secret";
const SEARCH_CONTAINER: &str = "halogen-search";
const SEARXNG_IMAGE: &str = "docker.io/searxng/searxng:latest";
const MIN_SEARCH_VERSION: &str = "0.21.0";

/// Get the search settings directory (machine-level).
#[must_use]
pub fn search_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("~/.config"))
        .join("halogen-flash")
        .join(SEARCH_DIR_NAME)
}

/// Get the search secret file path.
#[must_use]
pub fn search_secret_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("~/.config"))
        .join("halogen-flash")
        .join(SECRET_FILE)
}

/// Get the search container name.
#[must_use]
pub const fn search_container_name() -> &'static str {
    SEARCH_CONTAINER
}

/// Get the `SearXNG` image reference.
#[must_use]
pub const fn searxng_image() -> &'static str {
    SEARXNG_IMAGE
}

/// Minimum Halogen Flash version that supports web search.
#[must_use]
pub const fn min_search_version() -> &'static str {
    MIN_SEARCH_VERSION
}

/// Generate search service settings.yml and secret.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn write_search_settings(config: &crate::config::Config) -> AppResult<()> {
    let dir = search_dir();
    let secret_path = search_secret_path();

    std::fs::create_dir_all(&dir)?;
    set_permissions(&dir)?;

    let secret = if secret_path.exists() {
        std::fs::read_to_string(&secret_path)?.trim().to_string()
    } else {
        let secret = generate_secret()?;
        std::fs::write(&secret_path, &secret)?;
        set_permissions(&secret_path)?;
        secret
    };

    let port = config.get::<u16>("PORT", "PORT", 8731);
    let search_port = port + 1;
    let _search_port = if search_port == 8730 || search_port == 8731 {
        search_port + 1
    } else {
        search_port
    };

    let settings = format!(
        r#"use_default_settings: true
general:
  instance_name: "Halogen Search"
server:
  secret_key: "{secret}"
  limiter: false
search:
  formats:
    - html
    - json
"#
    );

    let settings_path = dir.join(SETTINGS_FILE);
    std::fs::write(&settings_path, settings)?;
    set_permissions(&settings_path)?;

    if let Some(parent) = secret_path.parent() {
        set_permissions(parent)?;
    }

    Ok(())
}

/// Migrate settings from old locations to machine-level directory.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn migrate_search_settings(project_root: &Path) -> AppResult<()> {
    let target_dir = search_dir();
    let target_secret = search_secret_path();

    let old_dirs = [
        project_root.join("search"),
        project_root.join("bin").join("search"),
    ];

    for old_dir in &old_dirs {
        if old_dir.exists()
            && std::fs::canonicalize(old_dir)? != std::fs::canonicalize(&target_dir)?
            && !target_dir.exists()
        {
            stop_search_container().await?;
            std::fs::rename(old_dir, &target_dir)?;
        }
    }

    let old_secrets = [
        project_root.join(".search-secret"),
        project_root.join("bin").join(".search-secret"),
    ];

    for old_secret in &old_secrets {
        if old_secret.exists()
            && std::fs::canonicalize(old_secret)? != std::fs::canonicalize(&target_secret)?
            && !target_secret.exists()
        {
            if let Some(parent) = target_secret.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::rename(old_secret, &target_secret)?;
        }
    }

    Ok(())
}

/// Check if config.env points to search service.
#[must_use]
pub fn is_search_configured(config: &crate::config::Config) -> bool {
    config
        .halogen_extra_env
        .as_ref()
        .is_some_and(|s| s.contains("HALOGEN_WEB_SEARCH_URL="))
}

/// Build the search URL for `HALOGEN_WEB_SEARCH_URL`.
///
/// The search service takes the first port after the server's port, skipping
/// the two the server keeps for itself.
///
/// # Arguments
///
/// * `config` — loaded configuration.
///
/// # Returns
///
/// The base address of the search service.
#[must_use]
pub fn build_search_url(config: &crate::config::Config) -> Option<String> {
    let port = config.get::<u16>("PORT", "PORT", 8731);
    let mut search_port = port + 1;
    while search_port == 8730 || search_port == 8731 {
        search_port += 1;
    }
    Some(format!("http://127.0.0.1:{search_port}"))
}

/// Update config.env to point to search service.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn enable_search_in_config(config_path: &Path, search_url: &str) -> AppResult<()> {
    let mut config = crate::config::Config::load(config_path)?;
    let extra_env = config.halogen_extra_env.unwrap_or_default();

    let mut pairs: Vec<String> = extra_env
        .split_whitespace()
        .filter(|pair| !pair.starts_with("HALOGEN_WEB_SEARCH_URL="))
        .map(std::string::ToString::to_string)
        .collect();

    pairs.push(format!("HALOGEN_WEB_SEARCH_URL={search_url}"));
    let new_extra = pairs.join(" ");
    config.halogen_extra_env = Some(new_extra.clone());

    crate::config::loader::rewrite_config_key(config_path, "HALOGEN_EXTRA_ENV", &new_extra, None)?;

    Ok(())
}

/// Generate a random secret for `SearXNG`.
fn generate_secret() -> AppResult<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| AppError::Generic {
        message: format!("failed to generate search secret: {e}"),
    })?;
    Ok(hex::encode(bytes))
}

/// Stop and remove the search container.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn stop_search_container() -> AppResult<()> {
    let output = std::process::Command::new("podman")
        .args(["stop", "-t", "5", SEARCH_CONTAINER])
        .output()?;

    if !output.status.success()
        && !String::from_utf8_lossy(&output.stderr).contains("No such container")
    {
        return Err(AppError::PodmanError {
            command: "podman stop".to_string(),
            message: String::from_utf8_lossy(&output.stderr).to_string(),
        });
    }

    let output = std::process::Command::new("podman")
        .args(["rm", "-f", SEARCH_CONTAINER])
        .output()?;

    if !output.status.success()
        && !String::from_utf8_lossy(&output.stderr).contains("No such container")
    {
        return Err(AppError::PodmanError {
            command: "podman rm".to_string(),
            message: String::from_utf8_lossy(&output.stderr).to_string(),
        });
    }

    Ok(())
}

/// Stop and remove the search container (async version).
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn stop_search_container_async() -> AppResult<()> {
    let output = Command::new("podman")
        .args(["stop", "-t", "5", SEARCH_CONTAINER])
        .output()
        .await?;

    if !output.status.success()
        && !String::from_utf8_lossy(&output.stderr).contains("No such container")
    {
        return Err(AppError::PodmanError {
            command: "podman stop".to_string(),
            message: String::from_utf8_lossy(&output.stderr).to_string(),
        });
    }

    let output = Command::new("podman")
        .args(["rm", "-f", SEARCH_CONTAINER])
        .output()
        .await?;

    if !output.status.success()
        && !String::from_utf8_lossy(&output.stderr).contains("No such container")
    {
        return Err(AppError::PodmanError {
            command: "podman rm".to_string(),
            message: String::from_utf8_lossy(&output.stderr).to_string(),
        });
    }

    Ok(())
}

fn set_permissions(path: &Path) -> AppResult<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(path)?.permissions();
        if path.is_dir() {
            perms.set_mode(0o700);
        } else {
            perms.set_mode(0o600);
        }
        std::fs::set_permissions(path, perms)?;
    }
    Ok(())
}

/// Show search service status.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn cmd_status(_config: &crate::config::Config) -> AppResult<()> {
    use crate::cli::output::{field, heading, scheme};

    let ver = get_server_version().await;

    heading(scheme(), "Search — the local web search");

    if !is_search_supported(ver.as_deref()) {
        match &ver {
            Some(version) => field(
                "Halogen Flash",
                &format!("v{version} does not know about search yet"),
            ),
            None => field("Halogen Flash", "not running"),
        }
        crate::cli::output::info("Update it: `hfs refresh --image latest`");
        return Ok(());
    }

    let container = search_container_name();
    let running = is_container_running(container).await?;
    let exists = container_exists(container).await?;

    let service = if running {
        "running".to_string()
    } else if exists {
        "stopped — start it: `hfs search start`".to_string()
    } else {
        "not set up — set it up: `hfs search install`".to_string()
    };
    field("Search service", &service);

    let pointed = if is_search_configured(&crate::config::Config::default()) {
        "yes".to_string()
    } else {
        "no — run `hfs search install`".to_string()
    };
    field("Halogen Flash", &pointed);

    match &ver {
        Some(version) => field(
            "Halogen Flash",
            &format!("v{version} — check it answers: `hfs search test`"),
        ),
        None => field("Halogen Flash", "not running"),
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
    if !local.exists() && !fallback.exists() {
        return Err(AppError::ConfigNotFound {
            path: "config.env (run `hfs setup` first)".to_string(),
        });
    }

    let ver = get_server_version().await;
    if !is_search_supported(ver.as_deref()) {
        let shown = ver.unwrap_or_else(|| "unknown".to_string());
        return Err(AppError::SearchNotSupported {
            reason: format!(
                "Halogen Flash v{shown} doesn't know about search yet. Update: `hfs refresh --image latest`"
            ),
        });
    }

    write_search_settings(config)?;

    let mut cfg = crate::config::Config::load(&local)?;
    let search_url = build_search_url(&cfg).ok_or_else(|| AppError::Generic {
        message: "the configuration holds no port for the search service".to_string(),
    })?;
    let extra_env = cfg.halogen_extra_env.unwrap_or_default();

    let mut pairs: Vec<String> = extra_env
        .split_whitespace()
        .filter(|pair| !pair.starts_with("HALOGEN_WEB_SEARCH_URL="))
        .map(std::string::ToString::to_string)
        .collect();

    pairs.push(format!("HALOGEN_WEB_SEARCH_URL={search_url}"));
    let new_extra = pairs.join(" ");
    cfg.halogen_extra_env = Some(new_extra.clone());

    crate::config::loader::rewrite_config_key(&local, "HALOGEN_EXTRA_ENV", &new_extra, None)?;

    crate::cli::output::ok("The searches now go through the local service.");

    if get_server_version().await.is_some() {
        start_service(config).await?;
        crate::cli::output::info(
            "Restart Halogen Flash to apply: `hfs stop`, then `hfs model use`.",
        );
    } else {
        crate::cli::output::info("Start the server: `hfs model use`, then `hfs search start`.");
    }

    Ok(())
}

/// Start search service.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn start_service(config: &crate::config::Config) -> AppResult<()> {
    let Some(container) = get_running_model_container().await? else {
        crate::cli::output::info(
            "Halogen Flash is not running. Run `hfs model use`, then `hfs search start`.",
        );
        return Ok(());
    };

    if is_container_running(search_container_name()).await? {
        crate::cli::output::ok("The search service is running.");
        return Ok(());
    }

    let _ = stop_search_container().await;

    if !image_exists(searxng_image()).await? {
        crate::cli::output::info("Downloading the search service (~100 MB)...");
    }

    let port = get_search_port(config);
    let output = Command::new("podman")
        .args([
            "run",
            "-d",
            "--name",
            search_container_name(),
            "--network",
            &format!("container:{container}"),
            "-e",
            &format!("SEARXNG_PORT={port}"),
            "-e",
            "SEARXNG_BIND_ADDRESS=127.0.0.1",
            "-v",
            &format!("{}:{}", search_dir().display(), "/etc/searxng:z"),
            searxng_image(),
        ])
        .output()
        .await?;

    if !output.status.success() {
        return Err(AppError::PodmanError {
            command: "podman run".to_string(),
            message: String::from_utf8_lossy(&output.stderr).to_string(),
        });
    }

    crate::cli::output::ok("The search service is running.");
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
            reason: format!("Halogen Flash v{version} doesn't know about search yet"),
        });
    }

    if !is_search_configured(&crate::config::Config::default()) {
        return Err(AppError::SearchNotSupported {
            reason: "Halogen Flash is not pointed at the service yet. Run `hfs search install`"
                .to_string(),
        });
    }

    if !is_container_running(search_container_name()).await? {
        return Err(AppError::SearchNotSupported {
            reason: "The search service is stopped. Run `hfs search start`.".to_string(),
        });
    }

    let port = config.get::<u16>("PORT", "PORT", 8731);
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
            message: format!("Search request failed: {}", response.status()),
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
                            "The server looked for the search service when it started and did not find it. Start the service while the model is still loading (`hfs search start`), then restart the server: `hfs stop`, `hfs model use`.",
                        );
                        return Ok(());
                    }
                    crate::cli::output::warn(&format!("The search failed: {err}"));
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
        if name.starts_with("halogen-") {
            let output = tokio::process::Command::new("podman")
                .args([
                    "inspect",
                    name,
                    "--format",
                    "{{range .Config.Env}}{{println .}}{{end}}",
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
        if parts.len() >= 2 {
            parts[0] > 0 || (parts[0] == 0 && parts[1] >= 21)
        } else {
            false
        }
    })
}

async fn get_running_model_container() -> AppResult<Option<String>> {
    let output = tokio::process::Command::new("podman")
        .args(["ps", "--format", "{{.Names}}"])
        .output()
        .await?;

    let names = String::from_utf8_lossy(&output.stdout);
    for name in names.lines() {
        if name.starts_with("halogen-") {
            return Ok(Some(name.to_string()));
        }
    }
    Ok(None)
}

async fn is_container_running(name: &str) -> AppResult<bool> {
    let output = tokio::process::Command::new("podman")
        .args(["ps", "--format", "{{.Names}}"])
        .output()
        .await?;

    let names = String::from_utf8_lossy(&output.stdout);
    Ok(names.lines().any(|n| n == name))
}

async fn container_exists(name: &str) -> AppResult<bool> {
    let output = tokio::process::Command::new("podman")
        .args(["ps", "-a", "--format", "{{.Names}}"])
        .output()
        .await?;

    let names = String::from_utf8_lossy(&output.stdout);
    Ok(names.lines().any(|n| n == name))
}

async fn image_exists(image: &str) -> AppResult<bool> {
    let output = tokio::process::Command::new("podman")
        .args(["image", "exists", image])
        .output()
        .await?;
    Ok(output.status.success())
}

fn get_search_port(config: &crate::config::Config) -> u16 {
    let port = config.get::<u16>("PORT", "PORT", 8731);
    let mut search_port = port + 1;
    if search_port == 8730 || search_port == 8731 {
        search_port += 1;
    }
    search_port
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
            message: format!("Failed to get models: {}", response.status()),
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
            message: "No model found".to_string(),
        })?;

    Ok(model.to_string())
}

/// Alias for backward compatibility.
///
/// # Arguments
///
/// * `config` — loaded configuration.
///
/// # Returns
///
/// Whether the configuration points at the search service.
#[must_use]
pub fn search_configured(config: &crate::config::Config) -> bool {
    is_search_configured(config)
}

mod tests {
    #[test]
    fn test_search_dir() {
        let dir = super::search_dir();
        assert!(dir.ends_with("halogen-flash/search"));
    }

    #[test]
    fn test_build_search_url() {
        for port in [8731_u16, 8729, 8730] {
            let config = crate::config::Config {
                port: Some(port),
                ..crate::config::Config::default()
            };
            let url = super::build_search_url(&config);
            assert_eq!(url, Some("http://127.0.0.1:8732".to_string()));
        }
    }

    #[test]
    fn test_is_search_configured() {
        let mut config = crate::config::Config::default();
        assert!(!super::is_search_configured(&config));

        config.halogen_extra_env = Some("HALOGEN_WEB_SEARCH_URL=http://localhost:8732".to_string());
        assert!(super::is_search_configured(&config));
    }
}
