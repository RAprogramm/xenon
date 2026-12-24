// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The versions report: what runs, what is pinned, when it was last
//! refreshed.

use std::io::{Write, stdout};

use crate::{
    cli::output::{ago_text, field, heading, hint, ok, scheme, warn},
    config::{Config, images::tag_of, load_machine_settings, state::last_upgrade},
    dev::install::staleness,
    error::AppResult,
    http::get,
    registry::upstream,
    time::now_secs
};

/// Show the versions and the last update dates.
///
/// The report reads the CLI binary, the engine (running, pinned, and the
/// newest the upstream publishes), the model files, and the two dates — the
/// last update check and the last successful upgrade. Nothing here talks to
/// the network: the upstream answer comes from the cache, and the age of the
/// cache is shown beside it.
///
/// # Errors
///
/// Returns an error when the last-upgrade record cannot be written.
pub async fn run() -> AppResult<()> {
    let colors = scheme();
    heading(colors, "Versions");
    {
        let mut out = stdout().lock();
        let _ = out.write_all(b"\n");
    }
    let config = load_machine_settings();
    let staleness = staleness();
    match staleness {
        Some(reason) => warn(&format!("CLI: {reason}")),
        None => ok(&format!(
            "CLI: {} · matches the repository",
            env!("CARGO_PKG_VERSION")
        ))
    }
    let cached = upstream::current();
    let upstream_latest = cached.latest_stable_version();
    let check_age = upstream::load_cache().map(|cache| {
        let minutes = now_secs().saturating_sub(cache.fetched_at) / 60;
        ago_text(minutes)
    });
    let pinned = config.as_ref().and_then(|config| {
        config
            .halogen_image
            .as_deref()
            .map(tag_of)
            .map(String::from)
    });
    let running = match &config {
        Some(config) => {
            let _spin = crate::cli::spinner::Spinner::start("Asking the server its version...");
            running_engine_version(config).await
        }
        None => None
    };
    let mut parts: Vec<String> = Vec::new();
    match (&running, &pinned) {
        (Some(run), pinned) => {
            parts.push(format!("running {run}"));
            if let Some(pinned) = pinned {
                parts.push(format!("image {pinned}"));
            }
        }
        (None, Some(pinned)) => {
            parts.push("not running".to_string());
            parts.push(format!("image {pinned}"));
        }
        (None, None) => warn("Engine: no image pinned — run `xenon init`")
    }
    if let Some(latest) = upstream_latest.as_deref() {
        parts.push(format!("upstream {latest}"));
    }
    if !parts.is_empty() {
        if running.is_some() {
            ok(&parts.join(" · "));
        } else {
            warn(&parts.join(" · "));
        }
    }
    if let Some(check_age) = check_age {
        field("Update check", &format!("{check_age} ago"));
    } else {
        field("Update check", "never — run `xenon update`");
    }
    match last_upgrade() {
        Some(record) => field("Last upgrade", &record),
        None => field("Last upgrade", "not recorded — run `xenon upgrade`")
    }
    if !cached.npu.is_empty() {
        field("NPU catalog", &format!("{} models", cached.npu.len()));
    }
    {
        let mut out = stdout().lock();
        let _ = out.write_all(b"\n");
    }
    hint("What is new: `xenon update` · apply it: `xenon upgrade`");
    Ok(())
}

/// The version the running server reports, when it runs.
async fn running_engine_version(config: &Config) -> Option<String> {
    let client = reqwest::Client::new();
    let url = format!("http://127.0.0.1:{}/health", config.server_port());
    let response = get(&client, &url, &config.api_key_or_empty()).await.ok()?;
    let payload: serde_json::Value = response.json().await.ok()?;
    payload
        .get("version")
        .and_then(|version| version.get("engine"))
        .and_then(serde_json::Value::as_str)
        .map(String::from)
}
