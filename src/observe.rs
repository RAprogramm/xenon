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

use tracing_appender::{
    non_blocking,
    non_blocking::WorkerGuard,
    rolling::{Builder, Rotation}
};
use tracing_subscriber::{EnvFilter, Layer, fmt, layer::SubscriberExt, util::SubscriberInitExt};

use crate::server::log_dir;

/// The number of daily journal files the folder keeps.
const JOURNAL_FILES_KEPT: usize = 14;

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
    let _ = std::fs::create_dir_all(&dir);
    let writer = Builder::new()
        .rotation(Rotation::DAILY)
        .filename_prefix("xenon.jsonl")
        .max_log_files(JOURNAL_FILES_KEPT)
        .build(&dir);
    let (journal, guard) = writer.map_or_else(|_| non_blocking(std::io::sink()), non_blocking);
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
    if std::env::var_os("XENON_LOG").is_some() || std::env::var_os("RUST_LOG").is_some() {
        registry
            .with(
                fmt::layer()
                    .with_writer(std::io::stderr)
                    .with_filter(filter)
            )
            .init();
    } else {
        registry.init();
    }
    guard
}
