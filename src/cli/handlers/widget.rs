// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The command that feeds the Mandara widget: the status and the log as two
//! plain files in the state directory.

use std::{
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH}
};

use crate::{
    cli::{handlers::pretty_log::format_for_widget, output::ok},
    config::Config,
    error::{AppError, AppResult},
    server::{self, status::SearchStatus}
};

/// The unit the refresh runs under.
const SERVICE_NAME: &str = "xenon-widget.service";
/// The timer that triggers the refresh.
const TIMER_NAME: &str = "xenon-widget.timer";
/// How many bytes of the newest log the head of the widget file reads: the
/// whole startup block of the server lives at the head of the log.
const LOG_HEAD_BYTES: usize = 65_536;
/// How many bytes of the newest log the tail of the widget file carries: the
/// recent events of the server.
const LOG_TAIL_BYTES: usize = 8_192;
/// The per-request metric line: the status rows carry its rates and
/// counters, so the widget log drops it entirely.
const METRIC_PREFIX: &str = "serve_api: mtp";
/// The per-request lines that repeat for every request: the widget file
/// drops them entirely.
const REPEATED_PREFIXES: [&str; 6] = [
    "head last row:",
    "joint heads:",
    "flash_serve: req",
    "flash_serve: grammar:",
    "kv pool: the region",
    "kv pool: moved"
];

/// Write the widget files, and manage the refresh timer when asked.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
/// * `timer` — install the timer that refreshes the files every 10 seconds.
/// * `no_timer` — remove the timer.
///
/// # Errors
///
/// Returns an error when the files cannot be written or systemd refuses.
pub async fn run(config: &Config, timer: bool, no_timer: bool) -> AppResult<()> {
    if no_timer {
        return remove_timer().await;
    }

    write_files(config).await?;

    if timer {
        install_timer().await
    } else {
        ok(&format!(
            "The widget files are in {}.",
            server::widget_dir().display()
        ));
        Ok(())
    }
}

/// Write the status document and the log tail into the widget directory.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
///
/// # Errors
///
/// Returns an error when the status cannot be read or a file cannot be
/// written.
async fn write_files(config: &Config) -> AppResult<()> {
    let dir = server::widget_dir();
    std::fs::create_dir_all(&dir)?;

    let status = server::server_status(config).await?;
    let (log_name, log_text) = log_for_widget()?;
    let (decode_now, prompt_now, compact_ms) = current_rates(&status)?;

    write_atomic(
        &dir.join("status.env"),
        &status_env(&status, &log_name, &decode_now, &prompt_now, &compact_ms)
    )?;
    write_atomic(&dir.join("log.txt"), &format_for_widget(&log_text))
}

/// The flat `KEY=value` document the widget reads.
fn status_env(
    status: &server::status::StatusOutput,
    log_name: &str,
    decode_now: &str,
    prompt_now: &str,
    compact_ms: &str
) -> String {
    let running = !status.container_status.is_empty() && status.container_status != "not running";
    let search = match status.search_status {
        SearchStatus::Running => "running",
        SearchStatus::Stopped => "stopped",
        SearchStatus::NotSetup => "not-setup"
    };

    let mut out = String::new();
    put(&mut out, "SCHEMA", "1");
    put(&mut out, "UPDATED_MS", &now_ms().to_string());
    put(&mut out, "RUNNING", if running { "1" } else { "0" });
    put(
        &mut out,
        "MODEL",
        &status
            .model
            .map_or_else(String::new, |model| model.as_str().to_string())
    );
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
            status.generated_tokens_total,
            status.decode_seconds_total
        ))
    );
    put(
        &mut out,
        "PROMPT_AVG_TOK_S",
        &decimal(average(
            status.prompt_tokens_total,
            status.prompt_seconds_total
        ))
    );
    put(
        &mut out,
        "GENERATED",
        &show(status.generated_tokens_total.as_ref())
    );
    put(&mut out, "REQUESTS", &show(status.requests_total.as_ref()));
    put(&mut out, "BUSY_FOR", &decimal(status.busy_for_s));
    put(&mut out, "DRAFTER", &show(status.drafter.as_ref()));
    put(
        &mut out,
        "DRAFT_TOTAL",
        &counter_text(status.draft_tokens_total)
    );
    put(
        &mut out,
        "DRAFT_ACCEPTED",
        &counter_text(status.draft_accepted_total)
    );
    put(&mut out, "COMPACT", &show(status.compact_total.as_ref()));
    put(&mut out, "COMPACT_MS", compact_ms);
    put(
        &mut out,
        "KV_USED",
        &show(status.kv_used_positions.as_ref())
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
    let decode_tokens = status.generated_tokens_total;
    let prompt_tokens = status.prompt_tokens_total;

    let dir = server::widget_dir();
    let previous = std::fs::read_to_string(dir.join("rate.env")).unwrap_or_default();
    let previous = rates_of(&previous);

    let decode = rate_since(
        decode_tokens,
        status.decode_seconds_total,
        number_of(&previous, "DECODE_TOKENS"),
        number_of(&previous, "DECODE_SECONDS")
    );
    let prompt = prompt_window(
        prompt_tokens,
        status.prompt_seconds_total,
        number_of(&previous, "PROMPT_TOKENS"),
        number_of(&previous, "PROMPT_SECONDS"),
        number_of(&previous, "PROMPT_RATE")
    );
    let (compact_total, compact_ms) = compact_counters(status.compact_total, &previous, now_ms());

    let mut sample = String::new();
    put(&mut sample, "DECODE_TOKENS", &counter_text(decode_tokens));
    put(
        &mut sample,
        "DECODE_SECONDS",
        &counter_text(status.decode_seconds_total)
    );
    put(&mut sample, "PROMPT_TOKENS", &counter_text(prompt_tokens));
    put(
        &mut sample,
        "PROMPT_SECONDS",
        &counter_text(status.prompt_seconds_total)
    );
    put(&mut sample, "PROMPT_RATE", &decimal(prompt));
    put(&mut sample, "COMPACT_TOTAL", &compact_total);
    put(&mut sample, "COMPACT_MS", &compact_ms);
    write_atomic(&dir.join("rate.env"), &sample)?;

    Ok((decimal(decode), decimal(prompt), compact_ms))
}

/// The compaction counters of one refresh and the moment of the newest
/// compaction, both as the strings the sample stores.
///
/// The engine's counters carry no timestamps, so the moment is measured
/// client side: the refresh that sees the sum grow is the moment it last
/// compacted. A sum that moves backwards — an engine restart — clears the
/// moment, and a first observation of a sum that is already up records no
/// moment rather than a false one. While the engine reports nothing, the
/// previous sample carries through untouched.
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
    let moment = compact_moment(cur, counter("COMPACT_TOTAL"), counter("COMPACT_MS"), now);
    (cur.to_string(), moment.to_string())
}

/// The moment of the newest compaction in milliseconds since the epoch, or
/// 0 when the engine never compacted or the moment is unknown.
fn compact_moment(cur_total: u64, prev_total: Option<u64>, prev_ms: Option<u64>, now: u64) -> u64 {
    let Some(prev_total) = prev_total else {
        return 0;
    };
    match cur_total.cmp(&prev_total) {
        std::cmp::Ordering::Less => 0,
        std::cmp::Ordering::Greater => now,
        std::cmp::Ordering::Equal => prev_ms.unwrap_or(0)
    }
}

/// The prompt rate of one window, carrying the last measured rate forward
/// when the window holds no prompt work.
///
/// Prefill is a burst at the start of a request and decode-only windows
/// follow it for minutes; a strict window then reads as no data and the
/// panel shows a dash although the server prefilled recently. The carried
/// rate is the speed of the last prefill that ran. A counter that moved
/// backwards — a server restart — drops the carried rate, so a stale value
/// never outlives the run that measured it.
fn prompt_window(
    cur_tokens: Option<f64>,
    cur_seconds: Option<f64>,
    prev_tokens: f64,
    prev_seconds: f64,
    carried: f64
) -> Option<f64> {
    if let Some(rate) = rate_since(cur_tokens, cur_seconds, prev_tokens, prev_seconds) {
        return Some(rate);
    }
    let restarted = cur_tokens.is_some_and(|cur| cur < prev_tokens);
    (cur_tokens.is_some() && !restarted && carried.is_finite()).then_some(carried)
}

/// The counters of one refresh as `KEY=value` lines, for the next one.
fn counter_text(value: Option<f64>) -> String {
    value.map_or_else(String::new, |value| value.to_string())
}

/// The `KEY=value` pairs of a document, empty when it is missing.
fn rates_of(text: &str) -> std::collections::HashMap<String, String> {
    text.lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

/// The number behind `key`, not a number when it is missing or malformed.
fn number_of(values: &std::collections::HashMap<String, String>, key: &str) -> f64 {
    values
        .get(key)
        .and_then(|value| value.parse().ok())
        .unwrap_or(f64::NAN)
}

/// The lifetime average: the total tokens over the total engine seconds.
/// `None` when the engine holds no seconds yet.
fn average(tokens: Option<f64>, seconds: Option<f64>) -> Option<f64> {
    let (tokens, seconds) = (tokens?, seconds?);
    (seconds > 0.001).then_some(tokens / seconds)
}

/// The rate of a window: the tokens gained over the seconds gained. `None`
/// when the window holds no gain, or the counters moved backwards.
fn rate_since(
    cur_tokens: Option<f64>,
    cur_seconds: Option<f64>,
    prev_tokens: f64,
    prev_seconds: f64
) -> Option<f64> {
    let (cur_tokens, cur_seconds) = (cur_tokens?, cur_seconds?);
    let gained_tokens = cur_tokens - prev_tokens;
    let gained_seconds = cur_seconds - prev_seconds;
    if gained_seconds > 0.001 && gained_tokens >= 0.0 {
        Some(gained_tokens / gained_seconds)
    } else {
        None
    }
}

/// `1` or `0` for an optional flag.
fn yes_no(value: Option<bool>) -> &'static str {
    if value == Some(true) { "1" } else { "0" }
}

/// The name of the newest log file and the widget's log text: the whole
/// startup block of the server plus the events between the requests — the
/// per-request metric lines go, the status rows carry what they repeat.
fn log_for_widget() -> AppResult<(String, String)> {
    let Some(path) = crate::cli::handlers::log::newest_log_path(&server::log_dir())? else {
        return Ok((String::new(), String::new()));
    };
    let name = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().to_string());

    let mut file = std::fs::File::open(&path)?;
    let len = file.metadata()?.len();
    if len <= (LOG_HEAD_BYTES + LOG_TAIL_BYTES) as u64 {
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        return Ok((name, String::from_utf8_lossy(&bytes).to_string()));
    }

    let head = read_head(&mut file)?;
    let tail = read_tail(&mut file)?;
    Ok((name, format!("{head}{tail}")))
}

/// The startup block of the log: its head, cut before the first per-request
/// metric line.
fn read_head(file: &mut std::fs::File) -> AppResult<String> {
    file.seek(SeekFrom::Start(0))?;
    let mut window = vec![0u8; LOG_HEAD_BYTES];
    let read = file.read(&mut window)?;
    window.truncate(read);
    let mut text = String::from_utf8_lossy(&window).to_string();
    if read >= LOG_HEAD_BYTES
        && let Some(at) = text.rfind('\n')
    {
        text.truncate(at + 1);
    }

    let mut head = String::new();
    for line in text.lines() {
        if line.starts_with(METRIC_PREFIX) {
            break;
        }
        if REPEATED_PREFIXES
            .iter()
            .any(|prefix| line.starts_with(prefix))
        {
            continue;
        }
        head.push_str(line);
        head.push('\n');
    }
    Ok(head)
}

/// The recent events of the log: its tail without the per-request lines —
/// the status rows already carry the rates and counters those lines repeat,
/// so the widget log keeps only what happens between the requests.
fn read_tail(file: &mut std::fs::File) -> AppResult<String> {
    file.seek(SeekFrom::End(
        -i64::try_from(LOG_TAIL_BYTES).unwrap_or(i64::MAX)
    ))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let mut text = String::from_utf8_lossy(&bytes).to_string();
    if let Some(at) = text.find('\n') {
        text.drain(..=at);
    }

    let mut tail = String::new();
    for line in text.lines() {
        if line.starts_with(METRIC_PREFIX) {
            continue;
        }
        if REPEATED_PREFIXES
            .iter()
            .any(|prefix| line.starts_with(prefix))
        {
            continue;
        }
        tail.push_str(line);
        tail.push('\n');
    }
    Ok(tail)
}

/// Write a file through a temporary one, so a reader never sees half of it.
///
/// # Arguments
///
/// * `path` — the file to write.
/// * `content` — what it holds.
///
/// # Errors
///
/// Returns an error when the file cannot be written or renamed.
fn write_atomic(path: &std::path::Path, content: &str) -> AppResult<()> {
    let tmp = path.with_extension("new");
    std::fs::write(&tmp, content)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Milliseconds since the Unix epoch.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or_default()
        })
}

/// The directory the user units of systemd live in.
fn unit_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/"))
        .join(".config/systemd/user")
}

/// Whether the machine answers as a user systemd instance.
async fn user_systemd_reachable() -> bool {
    tokio::process::Command::new("systemctl")
        .args(["--user", "show-environment"])
        .output()
        .await
        .is_ok_and(|output| output.status.success())
}

/// Run one `systemctl --user` command and fail when it does not work.
///
/// # Arguments
///
/// * `args` — the command and its arguments, without `--user`.
///
/// # Errors
///
/// Returns an error when systemd cannot be reached or answers with a failure.
async fn systemctl(args: &[&str]) -> AppResult<()> {
    let output = tokio::process::Command::new("systemctl")
        .arg("--user")
        .args(args)
        .output()
        .await
        .map_err(|error| AppError::Generic {
            message: format!("systemctl did not answer: {error}")
        })?;

    if !output.status.success() {
        return Err(AppError::Generic {
            message: format!(
                "`systemctl --user {}` did not work: {}",
                args.join(" "),
                String::from_utf8_lossy(&output.stderr).trim()
            )
        });
    }

    Ok(())
}

/// Install the timer that refreshes the widget files every 10 seconds.
///
/// # Errors
///
/// Returns an error when systemd cannot be reached or the units cannot be
/// written or enabled.
async fn install_timer() -> AppResult<()> {
    if !user_systemd_reachable().await {
        return Err(AppError::Generic {
            message: "This machine has no user systemd, so the widget timer cannot be set up."
                .to_string()
        });
    }

    let exe = std::env::current_exe()?.to_string_lossy().to_string();
    std::fs::create_dir_all(unit_dir())?;

    let service = format!(
        "[Unit]\nDescription=Xenon (writes the widget status files)\n\n[Service]\nType=oneshot\nExecStart={exe} widget\n"
    );
    let timer = "[Unit]\nDescription=Xenon widget refresh\n\n[Timer]\nOnBootSec=10s\nOnUnitActiveSec=10s\nAccuracySec=1s\n\n[Install]\nWantedBy=timers.target\n";

    std::fs::write(unit_dir().join(SERVICE_NAME), service)?;
    std::fs::write(unit_dir().join(TIMER_NAME), timer)?;

    systemctl(&["daemon-reload"]).await?;
    systemctl(&["enable", "--now", TIMER_NAME]).await?;

    ok("The widget files refresh every 10 seconds. Undo: `xenon widget --no-timer`");
    Ok(())
}

/// Remove the widget refresh timer and its units.
///
/// # Errors
///
/// Returns an error when systemd refuses or the units cannot be removed.
async fn remove_timer() -> AppResult<()> {
    if !unit_dir().join(TIMER_NAME).exists() {
        crate::cli::output::info("The widget timer is not installed.");
        return Ok(());
    }

    systemctl(&["disable", "--now", TIMER_NAME]).await?;
    for unit in [SERVICE_NAME, TIMER_NAME] {
        let path = unit_dir().join(unit);
        if path.exists() {
            std::fs::remove_file(&path)?;
        }
    }
    systemctl(&["daemon-reload"]).await?;

    ok("The widget timer is removed. The files keep the last status they got.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{compact_moment, prompt_window};

    const NAN: f64 = f64::NAN;

    #[test]
    fn a_window_with_prompt_work_rates_it() {
        let rate = prompt_window(Some(200.0), Some(2.0), 100.0, 1.0, NAN);
        assert!((rate.unwrap_or(0.0) - 100.0).abs() < 0.001);
    }

    #[test]
    fn a_decode_only_window_carries_the_last_prefill() {
        let rate = prompt_window(Some(200.0), Some(2.0), 200.0, 2.0, 883.7);
        assert!((rate.unwrap_or(0.0) - 883.7).abs() < 0.001);
    }

    #[test]
    fn a_restart_drops_the_carried_prefill() {
        let rate = prompt_window(Some(10.0), Some(0.1), 200.0, 2.0, 883.7);
        assert_eq!(rate, None);
    }

    #[test]
    fn an_unknown_counter_rates_nothing() {
        let rate = prompt_window(None, None, NAN, NAN, 883.7);
        assert_eq!(rate, None);
    }

    #[test]
    fn a_first_run_with_no_carry_rates_nothing() {
        let rate = prompt_window(Some(200.0), Some(2.0), NAN, NAN, NAN);
        assert_eq!(rate, None);
    }

    #[test]
    fn a_first_observation_records_no_compaction_moment() {
        assert_eq!(compact_moment(39, None, None, 1000), 0);
    }

    #[test]
    fn an_unchanged_sum_keeps_its_moment() {
        assert_eq!(compact_moment(39, Some(39), Some(500), 1000), 500);
    }

    #[test]
    fn a_grown_sum_stamps_the_refresh() {
        assert_eq!(compact_moment(40, Some(39), Some(500), 1000), 1000);
    }

    #[test]
    fn a_restart_clears_the_moment() {
        assert_eq!(compact_moment(3, Some(39), Some(500), 1000), 0);
    }
}
