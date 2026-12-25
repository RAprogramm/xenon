// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The versions report: what runs, what is pinned, when it was last
//! refreshed.

use std::io::{Write, stdout};

use crate::{
    cli::output::{
        VersionFacts, ago_text, field, heading, hint, hint_stderr, ok, print_json_result, scheme,
        version_document, warn
    },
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
/// Returns an error when the report cannot be printed.
pub async fn run(json: bool) -> AppResult<()> {
    let facts = gather().await;
    if json {
        print_json_result(Ok(version_document(&facts)))?;
        hint_stderr("What is new: `xenon update` · apply it: `xenon upgrade`");
        return Ok(());
    }
    print_human(&facts);
    Ok(())
}

/// Gather the version facts the reports read.
async fn gather() -> VersionFacts {
    let config = load_machine_settings();
    let staleness = staleness();
    let cached = upstream::current();
    let engine_upstream = cached.latest_stable_version();
    let checked_minutes_ago =
        upstream::load_cache().map(|cache| now_secs().saturating_sub(cache.fetched_at) / 60);
    let engine_pinned = config.as_ref().and_then(|config| {
        config
            .halogen_image
            .as_deref()
            .map(tag_of)
            .map(String::from)
    });
    let engine_running = match &config {
        Some(config) => {
            let _spin = crate::cli::spinner::Spinner::start("Asking the server its version...");
            running_engine_version(config).await
        }
        None => None
    };
    VersionFacts {
        cli_version: env!("CARGO_PKG_VERSION").to_string(),
        cli_reason: staleness,
        engine_running,
        engine_pinned,
        engine_upstream,
        checked_minutes_ago,
        last_upgrade: last_upgrade(),
        npu_catalog: cached.npu.len()
    }
}

/// Print the versions report for the eye.
fn print_human(facts: &VersionFacts) {
    let colors = scheme();
    heading(colors, "Versions");
    {
        let mut out = stdout().lock();
        let _ = out.write_all(b"\n");
    }
    match &facts.cli_reason {
        Some(reason) => warn(&format!("CLI: {reason}")),
        None => ok(&format!(
            "CLI: {} · matches the repository",
            facts.cli_version
        ))
    }
    let mut parts: Vec<String> = Vec::new();
    match (&facts.engine_running, &facts.engine_pinned) {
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
    if let Some(latest) = facts.engine_upstream.as_deref() {
        parts.push(format!("upstream {latest}"));
    }
    if !parts.is_empty() {
        if facts.engine_running.is_some() {
            ok(&parts.join(" · "));
        } else {
            warn(&parts.join(" · "));
        }
    }
    match facts.checked_minutes_ago {
        Some(minutes) => field("Update check", &format!("{} ago", ago_text(minutes))),
        None => field("Update check", "never — run `xenon update`")
    }
    match &facts.last_upgrade {
        Some(record) => field("Last upgrade", record),
        None => field("Last upgrade", "not recorded — run `xenon upgrade`")
    }
    if facts.npu_catalog > 0 {
        field("NPU catalog", &format!("{} models", facts.npu_catalog));
    }
    {
        let mut out = stdout().lock();
        let _ = out.write_all(b"\n");
    }
    hint("What is new: `xenon update` · apply it: `xenon upgrade`");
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
