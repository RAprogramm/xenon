// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The refreshes the widget writes: the full document and the bar value, at
//! the cadence the heartbeat asks for, on the interval a config key sets.

use std::fs::{create_dir_all, read_to_string};

use xenon_models::rates;

use super::{
    super::cadence::{Cadence, cadence},
    document::{append_telemetry, decimal, model_facts, models_rows, put, show, status_env},
    now_ms,
    rates::current_rates
};
use crate::{
    cli::handlers::{pretty_log::format_for_widget, widget::log::log_for_widget},
    config::Config,
    error::{AppError, AppResult},
    http::{client_with_timeout, get},
    paths::write_atomic,
    server
};

/// The seconds between the full refreshes while the widget is open.
pub const OPEN_SECS_DEFAULT: &str = "1";

/// The seconds between the bar refreshes while the widget is closed.
pub const CLOSED_SECS_DEFAULT: &str = "3";

/// Write the widget files at the cadence the heartbeat asks for.
///
/// The Mandara host touches the `open` file while the desktop widget is
/// displayed. A fresh heartbeat means the full document at the open
/// interval; a stale one means the bar value alone at the closed interval,
/// and the ticks in between write nothing. A machine that never saw the
/// heartbeat keeps the full document, at the closed interval — the
/// behavior the widget had before the contract existed, without the once
/// a second load.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
///
/// # Errors
///
/// Returns an error when the status cannot be read or a file cannot be
/// written.
pub async fn write_files(config: &Config) -> AppResult<()> {
    let dir = server::widget_dir();
    create_dir_all(&dir)?;
    let open_secs = widget_secs(config, "WIDGET_OPEN_SECS", OPEN_SECS_DEFAULT);
    let closed_secs = widget_secs(config, "WIDGET_CLOSED_SECS", CLOSED_SECS_DEFAULT);
    match cadence(&dir, open_secs, closed_secs) {
        Cadence::Full => full_write(config, &dir).await,
        Cadence::Bar => bar_write(config, &dir).await,
        Cadence::Skip => Ok(())
    }
}

/// The full refresh: the status document, the log tail, the rate sample,
/// and the hardware telemetry.
pub async fn full_write(config: &Config, dir: &std::path::Path) -> AppResult<()> {
    let status = server::server_status(config).await?;
    let (log_name, log_text) = log_for_widget()?;
    let (decode_now, prompt_now, compact_ms) = current_rates(&status)?;
    let telemetry = xenon_models::telemetry::first_device()
        .map_or_else(xenon_models::telemetry::Telemetry::default, |device| {
            xenon_models::telemetry::read(&device)
        });
    let facts = model_facts(&status, config);
    let models = fetch_models(config).await?;
    let mut document = status_env(
        &status,
        &log_name,
        &decode_now,
        &prompt_now,
        &compact_ms,
        &facts,
        &models
    );
    append_telemetry(&mut document, &telemetry);
    write_atomic(&dir.join("status.env"), &document)?;
    write_atomic(&dir.join("log.txt"), &format_for_widget(&log_text))
}

/// The models the server serves, as the document's model rows.
///
/// # Errors
///
/// Returns an error when the server does not answer or the body cannot be
/// read, the same way the status itself does.
async fn fetch_models(config: &Config) -> AppResult<String> {
    let port = config.server_port();
    let api_key = config.api_key_or_empty();
    let client = client_with_timeout(std::time::Duration::from_secs(3))?;
    let body = get(
        &client,
        &format!("http://127.0.0.1:{port}/v1/models"),
        &api_key
    )
    .await?
    .error_for_status()?
    .text()
    .await?;
    Ok(models_rows(&body))
}

/// The bar refresh: one light round of `/metrics` and `/health`, and the
/// bar file alone — no `/slots`, no models, no log.
pub async fn bar_write(config: &Config, dir: &std::path::Path) -> AppResult<()> {
    let port = config.server_port();
    let api_key = config.api_key_or_empty();
    let client = client_with_timeout(std::time::Duration::from_secs(3))?;
    let metrics: String = async {
        let response = get(
            &client,
            &format!("http://127.0.0.1:{port}/metrics"),
            &api_key
        )
        .await?
        .error_for_status()?;
        Ok::<String, AppError>(response.text().await?)
    }
    .await
    .unwrap_or_default();
    let in_flight: Option<u64> = async {
        let response = get(
            &client,
            &format!("http://127.0.0.1:{port}/health"),
            &api_key
        )
        .await?
        .error_for_status()?;
        let health: serde_json::Value = response.json().await?;
        Ok::<Option<u64>, AppError>(health.get("in_flight").and_then(serde_json::Value::as_u64))
    }
    .await
    .unwrap_or(None);
    let running = if metrics.is_empty() { "0" } else { "1" };
    let predicted = metrics_value(&metrics, "llamacpp:tokens_predicted_total");
    let predicted_seconds = metrics_value(&metrics, "llamacpp:tokens_predicted_seconds_total");
    let previous = read_to_string(dir.join("rate.env")).unwrap_or_default();
    let previous = rates::rates_of(&previous);
    let decode = rates::rate_since(
        predicted,
        predicted_seconds,
        rates::number_of(&previous, "DECODE_TOKENS"),
        rates::number_of(&previous, "DECODE_SECONDS")
    );
    let mut sample = String::new();
    put(&mut sample, "DECODE_TOKENS", &show(predicted.as_ref()));
    put(
        &mut sample,
        "DECODE_SECONDS",
        &show(predicted_seconds.as_ref())
    );
    put(&mut sample, "PROMPT_TOKENS", "");
    put(&mut sample, "PROMPT_SECONDS", "");
    put(&mut sample, "PROMPT_RATE", "");
    write_atomic(&dir.join("rate.env"), &sample)?;
    let mut bar = String::new();
    put(&mut bar, "SCHEMA", "1");
    put(&mut bar, "UPDATED_MS", &now_ms().to_string());
    put(&mut bar, "RUNNING", running);
    put(
        &mut bar,
        "IN_FLIGHT",
        &in_flight.map_or_else(String::new, |value| value.to_string())
    );
    put(&mut bar, "DECODE_TOK_S", &decimal(decode));
    write_atomic(&dir.join("bar.env"), &bar)
}

/// The value of one metric in a prometheus document.
pub fn metrics_value(metrics: &str, name: &str) -> Option<f64> {
    metrics.lines().find_map(|line| {
        line.strip_prefix(name)
            .and_then(|rest| rest.trim().parse().ok())
    })
}

/// The interval a config key sets, in seconds, clamped to 1..=60.
pub fn widget_secs(config: &Config, key: &str, default: &str) -> u64 {
    let raw = config.resolved_string(key, key, default);
    let seconds = raw
        .trim()
        .parse()
        .unwrap_or_else(|_| default.parse().unwrap_or(1));
    seconds.clamp(1, 60)
}
