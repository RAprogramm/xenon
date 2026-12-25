// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The observability layer: one structured journal of what the CLI did, so a
//! person, a script, or an agent can read the story of a run after the fact.
//!
//! Every event lands in a JSON lines journal under the log directory — one
//! object per line, with the span, the level, the fields, and the target, so
//! `jq` and an agent read it as readily as a person reads `xenon log`. The
//! same events print on stderr as readable lines when `XENON_LOG` (or
//! `RUST_LOG`) names a filter, and stay silent otherwise: the terminal keeps
//! answering with the command's output alone.
//!
//! The filter follows the usual `EnvFilter` grammar: a bare level sets the
//! default (`XENON_LOG=debug`), and per-module directives refine it
//! (`XENON_LOG=xenon=trace,reqwest=warn`). The journal keeps the newest 14
//! daily files and trims the rest itself.
//!
//! A panic writes its own line into the journal by hand before the process
//! dies: the binary aborts on a panic, so the buffered writer never gets the
//! chance to flush, and `strip = true` leaves nothing else behind.

use std::{
    env::{args, var_os},
    fs::create_dir_all,
    io::{Write, sink, stderr},
    panic::set_hook
};

use tracing_appender::{
    non_blocking,
    non_blocking::WorkerGuard,
    rolling::{Builder, Rotation}
};
use tracing_subscriber::{EnvFilter, Layer, fmt, layer::SubscriberExt, util::SubscriberInitExt};

use crate::server::log_dir;

/// The number of daily journal files the folder keeps.
const JOURNAL_FILES_KEPT: usize = 14;

/// Install the hook that writes a panic into the journal by hand.
///
/// The binary aborts on a panic, so the non-blocking writer never flushes
/// the events of the dying run. The hook writes one JSON line straight to
/// today's journal file: the panic message, its location, and the command
/// that was running.
pub fn install_panic_hook() {
    set_hook(Box::new(|info| {
        let location = info.location().map_or_else(String::new, |loc| {
            format!(
                "{file}:{line}:{column}",
                file = loc.file(),
                line = loc.line(),
                column = loc.column()
            )
        });
        let payload = info.payload_as_str().map_or_else(
            || "panic without a payload".to_string(),
            ToString::to_string
        );
        let command = args().nth(1).unwrap_or_else(|| "unknown".to_string());
        let now = jiff::ZonedDateTime::now();
        let line = journal_line(&now, &command, &location, &payload);
        let path = log_dir().join(format!("xenon.jsonl.{}", now.strftime("%Y-%m-%d")));
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(file, "{line}");
        }
    }));
}

/// The one JSON line the panic hook writes.
fn journal_line(
    now: &jiff::ZonedDateTime,
    command: &str,
    location: &str,
    payload: &str
) -> String {
    format!(
        "{{\"timestamp\":\"{timestamp}\",\"level\":\"ERROR\",\"message\":\"panic\",\"command\":{command},\"location\":{location},\"error\":{error}}}",
        timestamp = now.strftime("%Y-%m-%dT%H:%M:%S%.6fZ"),
        command = serde_json::to_string(command).unwrap_or_default(),
        location = serde_json::to_string(location).unwrap_or_default(),
        error = serde_json::to_string(payload).unwrap_or_default()
    )
}

/// Install the subscriber: the JSON journal always, the stderr view when an
/// env filter was asked for.
///
/// The returned guard must outlive the run — dropping it flushes and joins
/// the logging thread, so [`main`] holds it until the process ends.
///
/// # Returns
///
/// The worker guard of the journal writer.
///
/// [`main`]: crate
pub fn init() -> WorkerGuard {
    let dir = log_dir();
    let _ = create_dir_all(&dir);
    let writer = Builder::new()
        .rotation(Rotation::DAILY)
        .filename_prefix("xenon.jsonl")
        .max_log_files(JOURNAL_FILES_KEPT)
        .build(&dir);
    let (journal, guard) = writer.map_or_else(|_| non_blocking(sink()), non_blocking);
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("xenon=info"));
    let registry = tracing_subscriber::registry().with(
        fmt::layer()
            .json()
            .flatten_event(true)
            .with_span_events(fmt::format::FmtSpan::CLOSE)
            .with_writer(journal)
            .with_filter(filter.clone())
    );
    if var_os("XENON_LOG").is_some() || var_os("RUST_LOG").is_some() {
        registry
            .with(fmt::layer().with_writer(stderr).with_filter(filter))
            .init();
    } else {
        registry.init();
    }
    guard
}

#[cfg(test)]
mod tests {
    use super::journal_line;

    #[test]
    fn the_panic_line_is_one_valid_json_object() {
        let now = jiff::ZonedDateTime::now();
        let line = journal_line(&now, "model", "src/main.rs:10:5", "boom \"quoted\"");
        let value: serde_json::Value =
            serde_json::from_str(line.trim_end()).expect("the line parses");
        assert_eq!(value["level"], "ERROR");
        assert_eq!(value["message"], "panic");
        assert_eq!(value["command"], "model");
        assert_eq!(value["error"], "boom \"quoted\"");
        assert!(
            value["timestamp"]
                .as_str()
                .is_some_and(|ts| ts.ends_with('Z'))
        );
    }
}
