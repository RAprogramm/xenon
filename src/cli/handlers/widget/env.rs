// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The status document of the widget: the flat `KEY=value` file and the
//! rates it carries between refreshes.

use std::{
    fs::{create_dir_all, metadata, read_to_string},
    time::{SystemTime, UNIX_EPOCH}
};

use fleet_models::rates::{self, average};

use super::log::log_for_widget;
use crate::{
    cli::handlers::pretty_log::format_for_widget,
    config::Config,
    error::{AppError, AppResult},
    http::{client_with_timeout, get},
    paths::write_atomic,
    server::{self, status::SearchStatus},
    weights::gibibytes_f64
};

/// The seconds between the full refreshes while the widget is open.
pub const OPEN_SECS_DEFAULT: &str = "1";
/// The seconds between the bar refreshes while the widget is closed.
pub const CLOSED_SECS_DEFAULT: &str = "3";

/// How the refresh runs this cycle.
enum Cadence {
    /// The widget is open: the full document, the log tail and the rate
    /// sample. A machine whose heartbeat never appeared also lands here,
    /// gated on the closed interval so the document stays as fresh as the
    /// bar would be.
    Full,
    /// The widget is closed and the closed interval has run out: the bar
    /// value alone.
    Bar,
    /// The interval has not run out yet: this cycle writes nothing.
    Skip
}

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

/// The cadence of this run, from the heartbeat and the intervals.
fn cadence(dir: &std::path::Path, open_secs: u64, closed_secs: u64) -> Cadence {
    let heartbeat = dir.join("open");
    if !heartbeat.exists() {
        return if file_age_secs(&dir.join("status.env")) >= closed_secs {
            Cadence::Full
        } else {
            Cadence::Skip
        };
    }
    let age = file_age_secs(&heartbeat);
    let fresh_for = open_secs.saturating_mul(3).max(5);
    if age <= fresh_for {
        Cadence::Full
    } else if file_age_secs(&dir.join("bar.env")) >= closed_secs {
        Cadence::Bar
    } else {
        Cadence::Skip
    }
}

/// The full refresh: the status document, the log tail, the rate sample,
/// and the hardware telemetry.
async fn full_write(config: &Config, dir: &std::path::Path) -> AppResult<()> {
    let status = server::server_status(config).await?;
    let (log_name, log_text) = log_for_widget()?;
    let (decode_now, prompt_now, compact_ms) = current_rates(&status)?;
    let telemetry = fleet_models::telemetry::first_device()
        .map_or_else(fleet_models::telemetry::Telemetry::default, |device| {
            fleet_models::telemetry::read(&device)
        });
    let mut document = status_env(&status, &log_name, &decode_now, &prompt_now, &compact_ms);
    append_telemetry(&mut document, &telemetry);
    write_atomic(&dir.join("status.env"), &document)?;
    write_atomic(&dir.join("log.txt"), &format_for_widget(&log_text))
}

/// The bar refresh: one light round of `/metrics` and `/health`, and the
/// bar file alone — no `/slots`, no models, no log.
async fn bar_write(config: &Config, dir: &std::path::Path) -> AppResult<()> {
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
fn metrics_value(metrics: &str, name: &str) -> Option<f64> {
    metrics.lines().find_map(|line| {
        line.strip_prefix(name)
            .and_then(|rest| rest.trim().parse().ok())
    })
}

/// The seconds since a file was last touched, large when it is missing.
fn file_age_secs(path: &std::path::Path) -> u64 {
    let Ok(meta) = metadata(path) else {
        return u64::MAX;
    };
    let modified = meta
        .modified()
        .ok()
        .and_then(|moment| moment.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_secs());
    now_ms().saturating_sub(modified.saturating_mul(1000)) / 1000
}

/// The interval a config key sets, in seconds, clamped to 1..=60.
pub fn widget_secs(config: &Config, key: &str, default: &str) -> u64 {
    let raw = config.get_string(key, key, default);
    let seconds = raw
        .trim()
        .parse()
        .unwrap_or_else(|_| default.parse().unwrap_or(1));
    seconds.clamp(1, 60)
}

/// The gibibytes a byte count turns into, without losing bits on the way.
fn gib_from_bytes(bytes: u64) -> f64 {
    gibibytes_f64(bytes)
}

/// The hardware telemetry of the machine, as extra `KEY=value` lines.
fn append_telemetry(document: &mut String, telemetry: &fleet_models::telemetry::Telemetry) {
    let Some(gpu) = &telemetry.gpu else {
        return;
    };
    let put_opt = |document: &mut String, key: &str, value: Option<String>| {
        if let Some(text) = value.filter(|text| !text.is_empty()) {
            put(document, key, &text);
        }
    };
    put_opt(
        document,
        "GPU_TEMP_C",
        gpu.temperature_c.map(|value| format!("{value:.0}"))
    );
    put_opt(
        document,
        "GPU_JUNCTION_C",
        gpu.junction_c.map(|value| format!("{value:.0}"))
    );
    put_opt(
        document,
        "GPU_POWER_W",
        gpu.power_w.map(|value| format!("{value:.0}"))
    );
    put_opt(
        document,
        "GPU_BUSY",
        gpu.busy.map(|value| format!("{:.0}", value * 100.0))
    );
    put_opt(
        document,
        "VRAM_USED_GIB",
        gpu.vram_used
            .map(|bytes| format!("{:.1}", gib_from_bytes(bytes)))
    );
    put_opt(
        document,
        "VRAM_TOTAL_GIB",
        gpu.vram_total
            .map(|bytes| format!("{:.0}", gib_from_bytes(bytes)))
    );
    put_opt(
        document,
        "GTT_USED_GIB",
        gpu.gtt_used
            .map(|bytes| format!("{:.1}", gib_from_bytes(bytes)))
    );
    put_opt(
        document,
        "GTT_TOTAL_GIB",
        gpu.gtt_total
            .map(|bytes| format!("{:.0}", gib_from_bytes(bytes)))
    );
}

/// The flat `KEY=value` document the widget reads.
fn status_env(
    status: &server::status::StatusOutput,
    log_name: &str,
    decode_now: &str,
    prompt_now: &str,
    compact_ms: &str
) -> String {
    let running = status.is_running();
    let search = match status.search_status {
        SearchStatus::Running => "running",
        SearchStatus::Unreachable => "unreachable",
        SearchStatus::Stopped => "stopped",
        SearchStatus::NotSetup => "not-setup"
    };
    let mut out = String::new();
    put(&mut out, "SCHEMA", "1");
    put(&mut out, "UPDATED_MS", &now_ms().to_string());
    put(&mut out, "RUNNING", if running { "1" } else { "0" });
    put(&mut out, "MODEL", &show(status.model.as_ref()));
    put(&mut out, "VERSION", &show(status.version.as_ref()));
    put(&mut out, "PORT", &status.port.to_string());
    put(&mut out, "CONTAINER", &status.container_status);
    put(&mut out, "CONTEXT", &show(status.context.as_ref()));
    put(
        &mut out,
        "CONTEXT_USED",
        &show(status.context_used_positions.as_ref())
    );
    put(&mut out, "VISION", yes_no(status.vision));
    put(&mut out, "SLOTS", &show(status.slots.as_ref()));
    put(&mut out, "IN_FLIGHT", &show(status.in_flight.as_ref()));
    put(&mut out, "QUEUED", &show(status.queued.as_ref()));
    put(&mut out, "DECODE_TOK_S", decode_now);
    put(&mut out, "PROMPT_TOK_S", prompt_now);
    put(
        &mut out,
        "DECODE_AVG_TOK_S",
        &decimal(average(
            status.metrics.generated_tokens_total,
            status.metrics.decode_seconds_total
        ))
    );
    put(
        &mut out,
        "PROMPT_AVG_TOK_S",
        &decimal(average(
            status.metrics.prompt_tokens_total,
            status.metrics.prompt_seconds_total
        ))
    );
    put(
        &mut out,
        "GENERATED",
        &show(status.metrics.generated_tokens_total.as_ref())
    );
    put(
        &mut out,
        "REQUESTS",
        &show(status.metrics.requests_total.as_ref())
    );
    put(&mut out, "BUSY_FOR", &decimal(status.metrics.busy_for_s));
    put(&mut out, "DRAFTER", &show(status.drafter.as_ref()));
    put(
        &mut out,
        "DRAFT_TOTAL",
        &show(status.metrics.draft_tokens_total.as_ref())
    );
    put(
        &mut out,
        "DRAFT_ACCEPTED",
        &show(status.metrics.draft_accepted_total.as_ref())
    );
    put(
        &mut out,
        "COMPACT",
        &show(status.metrics.compact_total.as_ref())
    );
    put(&mut out, "COMPACT_MS", compact_ms);
    put(
        &mut out,
        "KV_USED",
        &show(status.metrics.kv_used_positions.as_ref())
    );
    put(
        &mut out,
        "KV_TOTAL",
        &show(status.kv_pool_positions.as_ref())
    );
    put(&mut out, "KV_TYPE", &show(status.kv_cache_type.as_ref()));
    put(&mut out, "SEARCH", search);
    put(&mut out, "NPU", &status.npu_sidecars.join(","));
    put(&mut out, "LOG", log_name);
    out
}

/// Append one `KEY=value` line.
fn put(out: &mut String, key: &str, value: &str) {
    out.push_str(key);
    out.push('=');
    out.push_str(value);
    out.push('\n');
}

/// The value of an optional field, empty when it is missing.
fn show<T: std::fmt::Display>(value: Option<&T>) -> String {
    value.map_or_else(String::new, ToString::to_string)
}

/// A rate with one decimal, empty when it is missing.
fn decimal(value: Option<f64>) -> String {
    value.map_or_else(String::new, |value| format!("{value:.1}"))
}

/// The current decode and prompt rates: the tokens each counter gained
/// since the previous refresh, over the engine seconds it gained. The
/// server's own rates are a lifetime average and stale the moment the
/// server idles; the delta is the speed of the window that just ran. Empty
/// until two refreshes hold a window, and empty after a restart resets the
/// counters. Along with them, the moment of the newest KV compaction.
fn current_rates(status: &server::status::StatusOutput) -> AppResult<(String, String, String)> {
    let decode_tokens = status.metrics.generated_tokens_total;
    let prompt_tokens = status.metrics.prompt_tokens_total;
    let dir = server::widget_dir();
    let previous = read_to_string(dir.join("rate.env")).unwrap_or_default();
    let previous = rates::rates_of(&previous);
    let decode = rates::rate_since(
        decode_tokens,
        status.metrics.decode_seconds_total,
        rates::number_of(&previous, "DECODE_TOKENS"),
        rates::number_of(&previous, "DECODE_SECONDS")
    );
    let prompt = rates::prompt_window(
        prompt_tokens,
        status.metrics.prompt_seconds_total,
        rates::number_of(&previous, "PROMPT_TOKENS"),
        rates::number_of(&previous, "PROMPT_SECONDS"),
        rates::number_of(&previous, "PROMPT_RATE")
    );
    let (compact_total, compact_ms) =
        compact_counters(status.metrics.compact_total, &previous, now_ms());
    let mut sample = String::new();
    put(&mut sample, "DECODE_TOKENS", &show(decode_tokens.as_ref()));
    put(
        &mut sample,
        "DECODE_SECONDS",
        &show(status.metrics.decode_seconds_total.as_ref())
    );
    put(&mut sample, "PROMPT_TOKENS", &show(prompt_tokens.as_ref()));
    put(
        &mut sample,
        "PROMPT_SECONDS",
        &show(status.metrics.prompt_seconds_total.as_ref())
    );
    put(&mut sample, "PROMPT_RATE", &decimal(prompt));
    put(&mut sample, "COMPACT_TOTAL", &compact_total);
    put(&mut sample, "COMPACT_MS", &compact_ms);
    write_atomic(&dir.join("rate.env"), &sample)?;
    Ok((decimal(decode), decimal(prompt), compact_ms))
}

/// The compaction counters of one refresh and the moment of the newest
/// compaction, both as the strings the sample stores.
fn compact_counters(
    cur: Option<u64>,
    previous: &std::collections::HashMap<String, String>,
    now: u64
) -> (String, String) {
    let Some(cur) = cur else {
        return (
            previous.get("COMPACT_TOTAL").cloned().unwrap_or_default(),
            previous.get("COMPACT_MS").cloned().unwrap_or_default()
        );
    };
    let counter = |key: &str| previous.get(key).and_then(|value| value.parse().ok());
    let moment = rates::compact_moment(cur, counter("COMPACT_TOTAL"), counter("COMPACT_MS"), now);
    (cur.to_string(), moment.to_string())
}

/// `1` or `0` for an optional flag.
fn yes_no(value: Option<bool>) -> &'static str {
    if value == Some(true) { "1" } else { "0" }
}

/// Milliseconds since the Unix epoch.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or_default()
        })
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{self, OpenOptions},
        path::Path,
        time::{Duration, SystemTime}
    };

    use super::{Cadence, OPEN_SECS_DEFAULT, cadence, widget_secs};
    use crate::config::{Config, fields::try_set_all};

    /// A file in `dir`, aged by the given number of seconds.
    fn aged(dir: &Path, name: &str, secs: u64) {
        let path = dir.join(name);
        fs::write(&path, "").expect("the file is written");
        let moment = SystemTime::now() - Duration::from_secs(secs);
        OpenOptions::new()
            .write(true)
            .open(&path)
            .expect("the file opens")
            .set_modified(moment)
            .expect("the age is set");
    }

    /// A directory of its own for one test, removed when the test ends.
    fn sandbox(name: &str) -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix(&format!("widget-cadence-{name}-"))
            .tempdir()
            .expect("the directory is created")
    }

    #[test]
    fn a_fresh_heartbeat_asks_for_the_full_document() {
        let dir = sandbox("fresh");
        aged(dir.path(), "open", 0);
        assert!(matches!(cadence(dir.path(), 1, 3), Cadence::Full));
    }

    #[test]
    fn a_stale_heartbeat_with_a_fresh_bar_writes_nothing() {
        let dir = sandbox("stale-fresh-bar");
        aged(dir.path(), "open", 30);
        aged(dir.path(), "bar.env", 1);
        assert!(matches!(cadence(dir.path(), 1, 3), Cadence::Skip));
    }

    #[test]
    fn a_stale_heartbeat_with_an_aged_bar_asks_for_the_bar() {
        let dir = sandbox("stale-aged-bar");
        aged(dir.path(), "open", 30);
        aged(dir.path(), "bar.env", 3);
        assert!(matches!(cadence(dir.path(), 1, 3), Cadence::Bar));
    }

    #[test]
    fn a_missing_heartbeat_keeps_the_full_document_at_the_closed_interval() {
        let dir = sandbox("no-heartbeat");
        assert!(matches!(cadence(dir.path(), 1, 3), Cadence::Full));
        aged(dir.path(), "status.env", 1);
        assert!(matches!(cadence(dir.path(), 1, 3), Cadence::Skip));
        aged(dir.path(), "status.env", 3);
        assert!(matches!(cadence(dir.path(), 1, 3), Cadence::Full));
    }

    #[test]
    fn a_configured_interval_wins_over_the_default() {
        let mut config = Config::default();
        try_set_all(&mut config, "WIDGET_OPEN_SECS", "2", "test").expect("the value fits");
        assert_eq!(
            widget_secs(&config, "WIDGET_OPEN_SECS", OPEN_SECS_DEFAULT),
            2
        );
    }
}
