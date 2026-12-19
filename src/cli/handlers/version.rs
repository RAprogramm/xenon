// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The versions report: what runs, what is pinned, when it was last
//! refreshed.

use crate::{
    cli::output::{field, heading, hint, ok, scheme, warn},
    config::{Config, source_path},
    error::AppResult,
    registry::upstream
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
    println!();

    let config = machine_settings();

    let staleness = crate::dev::install::staleness();
    match staleness {
        Some(reason) => warn(&format!("CLI: {reason}")),
        None => ok(&format!(
            "CLI: {} · matches the repository",
            env!("CARGO_PKG_VERSION")
        ))
    }

    let cached = upstream::current();
    let upstream_latest = cached.latest_stable_version();
    let check_age = cached
        .fetched_at
        .gt(&0)
        .then(|| age_text(upstream::now_secs().saturating_sub(cached.fetched_at)));

    let pinned = config.as_ref().and_then(|config| {
        config
            .halogen_image
            .as_deref()
            .map(crate::config::images::tag_of)
            .map(String::from)
    });
    let running = match &config {
        Some(config) => running_engine_version(config).await,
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

    match crate::config::state::last_upgrade() {
        Some(record) => field("Last upgrade", &record),
        None => field("Last upgrade", "not recorded — run `xenon upgrade`")
    }

    if !cached.npu.is_empty() {
        field("NPU catalog", &format!("{} models", cached.npu.len()));
    }

    println!();
    hint("What is new: `xenon update` · apply it: `xenon upgrade`");
    Ok(())
}

/// The version the running server reports, when it runs.
async fn running_engine_version(config: &Config) -> Option<String> {
    let client = reqwest::Client::new();
    let url = format!("http://127.0.0.1:{}/health", config.server_port());
    let response = crate::http::get(&client, &url, &config.api_key_or_empty())
        .await
        .ok()?;
    let payload: serde_json::Value = response.json().await.ok()?;
    payload
        .get("version")
        .and_then(|version| version.get("engine"))
        .and_then(serde_json::Value::as_str)
        .map(String::from)
}

/// The machine's settings, when they exist.
fn machine_settings() -> Option<Config> {
    let path = source_path();
    path.exists()
        .then(|| Config::load_ignoring_unknown_keys(&path).ok())
        .flatten()
}

/// The human text for an age in seconds.
fn age_text(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 60 * 60 {
        format!("{}m", seconds / 60)
    } else if seconds < 24 * 60 * 60 {
        format!("{}h", seconds / (60 * 60))
    } else {
        format!("{}d", seconds / (24 * 60 * 60))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_age_reads_in_human_units() {
        assert_eq!(age_text(30), "30s");
        assert_eq!(age_text(60), "1m");
        assert_eq!(age_text(45 * 60), "45m");
        assert_eq!(age_text(3 * 60 * 60), "3h");
        assert_eq!(age_text(2 * 24 * 60 * 60), "2d");
    }
}
