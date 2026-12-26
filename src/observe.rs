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
//! Two filters shape the two layers. An explicit `XENON_LOG` (or `RUST_LOG`)
//! drives both exactly as written, in the usual `EnvFilter` grammar: a bare
//! level sets the default (`XENON_LOG=debug`), and per-module directives
//! refine it (`XENON_LOG=xenon=trace,reqwest=warn`). With no env filter set,
//! the stderr view stays silent and the journal records wider than the human
//! view: the `xenon` crate at `debug`, so a failed run's story keeps the
//! detail it needs while every other target holds its level. The journal
//! keeps the newest 14 daily files and trims the rest itself.
//!
//! The stderr view leaves out the targets that print their lines on the
//! terminal themselves — the CLI's message helpers and the voice crate's
//! notes — so no line ever prints twice; the journal keeps every one of them.
//!
//! A panic writes its own line into the journal by hand before the process
//! dies: the binary aborts on a panic, so the buffered writer never gets the
//! chance to flush, and `strip = true` leaves nothing else behind.
//!
//! Every record carries a run id: a short random hex string generated once
//! per process. The root span in the entry point flattens it onto every
//! event, and the panic hook writes it by hand, so all the lines of one run
//! can be picked out of the shared journal with `jq 'select(.run_id)'`.
//!
//! Every span is recorded twice: a `new` line when the span begins and a
//! `close` line when it ends, the close line carrying the time the
//! operation spent busy and idle. The entry point opens the root `command`
//! span around the whole run; inside it the long operations open spans of
//! their own — a `download` span for the weights, a `start` span for the
//! server, a `switch` span for a model switch, and the container teardown
//! steps. Events nest under the span they ran in, and the `spans` list on
//! every record names the spans it is inside, so the journal reads as one
//! tree from the command down to the operation that made each line.

use std::{
    env::{args, var_os},
    fs::create_dir_all,
    io::{Write, sink, stderr},
    panic::set_hook,
    sync::OnceLock
};

use tracing_appender::{
    non_blocking,
    non_blocking::WorkerGuard,
    rolling::{Builder, Rotation}
};
use tracing_subscriber::{
    EnvFilter, Layer, filter::Directive, fmt, layer::SubscriberExt, util::SubscriberInitExt
};
use uuid::Uuid;

use crate::server::log_dir;

/// The number of daily journal files the folder keeps.
const JOURNAL_FILES_KEPT: usize = 14;

/// The journal's default filter, used when no env filter names one.
///
/// The journal is the audit layer, so it records wider than the human view:
/// the `xenon` crate at `debug` keeps the detail a failed run's story needs.
/// Every other target stays at its default level, so no dependency floods the
/// journal with debug lines.
const DEFAULT_JOURNAL_FILTER: &str = "xenon=debug";

/// The run id length in hex characters: four bytes, eight characters.
const RUN_ID_HEX_LEN: usize = 8;

/// The run id of this process, generated on first use.
static RUN_ID: OnceLock<String> = OnceLock::new();

/// The run id: a short random hex string, unique to one process.
///
/// Every journal record carries it — the root span flattens it onto every
/// event, and the panic hook writes it by hand — so the lines of one run
/// can be picked out of the shared journal. The id is generated on first
/// use and stays the same for the whole run.
pub fn run_id() -> &'static str {
    RUN_ID.get_or_init(fresh_run_id)
}

/// Generate a fresh run id: the first four bytes of a random UUID, hex.
fn fresh_run_id() -> String {
    let id = Uuid::new_v4().as_simple().to_string();
    id.chars().take(RUN_ID_HEX_LEN).collect()
}

/// The targets the stderr view leaves out.
///
/// The CLI's message helpers and the voice crate print their lines on the
/// terminal themselves, so the stderr view would repeat lines the reader
/// already sees. [`crate::cli::output::JOURNAL_TARGET`] owns the first name;
/// the voice crate's notes reach the terminal through the printer the binary
/// installs. The journal keeps every one of these targets.
const STDERR_VIEW_EXCLUSIONS: [&str; 2] = ["xenon::cli::output::text=off", "xenon_voice=off"];

/// Install the hook that writes a panic into the journal by hand.
///
/// The binary aborts on a panic, so the non-blocking writer never flushes
/// the events of the dying run. The hook writes one JSON line straight to
/// today's journal file: the run id, the panic message, its location, and
/// the command that was running.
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
        let line = journal_line(&now, run_id(), &command, &location, &payload);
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
    run_id: &str,
    command: &str,
    location: &str,
    payload: &str
) -> String {
    format!(
        "{{\"timestamp\":\"{timestamp}\",\"run_id\":{run_id},\"level\":\"ERROR\",\"message\":\"panic\",\"command\":{command},\"location\":{location},\"error\":{error}}}",
        timestamp = now.strftime("%Y-%m-%dT%H:%M:%S%.6fZ"),
        run_id = serde_json::to_string(run_id).unwrap_or_default(),
        command = serde_json::to_string(command).unwrap_or_default(),
        location = serde_json::to_string(location).unwrap_or_default(),
        error = serde_json::to_string(payload).unwrap_or_default()
    )
}

/// The span events the journal records: the start of every span and its end.
///
/// `NEW` writes one line when an operation begins, carrying the fields the
/// span names; `CLOSE` writes one line when it ends, carrying the time the
/// operation spent busy and idle. `ENTER` and `EXIT` stay out: inside an
/// async operation they fire on every poll, and the journal would fill with
/// lines a start and an end already say.
fn journal_span_events() -> fmt::format::FmtSpan {
    fmt::format::FmtSpan::NEW | fmt::format::FmtSpan::CLOSE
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
    let filter = journal_filter();
    let registry = tracing_subscriber::registry().with(
        fmt::layer()
            .json()
            .flatten_event(true)
            .with_span_events(journal_span_events())
            .with_writer(journal)
            .with_filter(filter.clone())
    );
    if var_os("XENON_LOG").is_some() || var_os("RUST_LOG").is_some() {
        registry
            .with(
                fmt::layer()
                    .with_writer(stderr)
                    .with_filter(stderr_view(&filter))
            )
            .init();
    } else {
        registry.init();
    }
    guard
}

/// The filter the journal reads: the user's explicit filter when one names
/// one, and the wider default when none does.
fn journal_filter() -> EnvFilter {
    explicit_env_filter().unwrap_or_else(default_journal_filter)
}

/// The user's explicit filter: `XENON_LOG` first, then `RUST_LOG`, and `None`
/// when neither names one. An explicit filter drives the journal exactly as
/// written — the user asked for it.
fn explicit_env_filter() -> Option<EnvFilter> {
    var_os("XENON_LOG")
        .and_then(|value| value.into_string().ok())
        .and_then(|value| EnvFilter::try_new(value).ok())
        .or_else(|| EnvFilter::try_from_default_env().ok())
}

/// The journal's default filter: the `xenon` crate at `debug`, wider than the
/// human view's `xenon=info`.
fn default_journal_filter() -> EnvFilter {
    EnvFilter::new(DEFAULT_JOURNAL_FILTER)
}

/// The filter of the stderr view: the journal's filter with the targets that
/// print on the terminal themselves turned off, so no line prints twice.
fn stderr_view(filter: &EnvFilter) -> EnvFilter {
    let mut view = filter.clone();
    for exclusion in STDERR_VIEW_EXCLUSIONS {
        if let Ok(directive) = exclusion.parse::<Directive>() {
            view = view.add_directive(directive);
        }
    }
    view
}

#[cfg(test)]
mod tests {
    use std::{
        env::{remove_var, set_var},
        io::Write,
        sync::{Arc, Mutex}
    };

    use tracing_subscriber::{
        EnvFilter, Layer as _, fmt::MakeWriter, layer::SubscriberExt, registry
    };

    use super::{
        RUN_ID, STDERR_VIEW_EXCLUSIONS, default_journal_filter, fresh_run_id, journal_filter,
        journal_line, journal_span_events, run_id, stderr_view
    };

    /// A sink that keeps the JSON the journal layer writes, one object per
    /// line.
    #[derive(Clone)]
    struct Capture(Arc<Mutex<Vec<u8>>>);

    impl Write for Capture {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .expect("the capture lock")
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> MakeWriter<'a> for Capture {
        type Writer = Self;

        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    /// Run the closure under a journal-shaped layer and read the records it
    /// wrote, one object per line.
    fn journal_lines(run: impl FnOnce()) -> Vec<serde_json::Value> {
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let subscriber = registry().with(
            tracing_subscriber::fmt::layer()
                .json()
                .flatten_event(true)
                .with_span_events(journal_span_events())
                .with_writer(Capture(Arc::clone(&bytes)))
                .with_filter(EnvFilter::new("trace"))
        );
        tracing::subscriber::with_default(subscriber, run);
        let written = bytes.lock().expect("the capture lock");
        String::from_utf8_lossy(&written)
            .lines()
            .map(|line| serde_json::from_str(line).expect("each line is one JSON object"))
            .collect()
    }

    #[test]
    fn the_panic_line_is_one_valid_json_object() {
        let now = jiff::ZonedDateTime::now();
        let line = journal_line(
            &now,
            "a1b2c3d4",
            "model",
            "src/main.rs:10:5",
            "boom \"quoted\""
        );
        let value: serde_json::Value =
            serde_json::from_str(line.trim_end()).expect("the line parses");
        assert_eq!(value["level"], "ERROR");
        assert_eq!(value["message"], "panic");
        assert_eq!(value["run_id"], "a1b2c3d4");
        assert_eq!(value["command"], "model");
        assert_eq!(value["error"], "boom \"quoted\"");
        assert!(
            value["timestamp"]
                .as_str()
                .is_some_and(|ts| ts.ends_with('Z'))
        );
    }

    #[test]
    fn the_run_id_is_eight_lowercase_hex_characters() {
        let id = fresh_run_id();
        assert_eq!(id.len(), super::RUN_ID_HEX_LEN);
        assert!(
            id.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
    }

    #[test]
    fn the_run_id_stays_the_same_across_calls() {
        let first = run_id();
        assert_eq!(first, run_id());
        assert_eq!(Some(first), RUN_ID.get().map(String::as_str));
    }

    #[test]
    fn fresh_run_ids_do_not_repeat() {
        let ids: std::collections::HashSet<String> = (0..100).map(|_| fresh_run_id()).collect();
        assert_eq!(ids.len(), 100);
    }

    #[test]
    fn the_stderr_view_leaves_the_terminal_lines_out() {
        let view = stderr_view(&EnvFilter::new("xenon=info"));
        let text = view.to_string();
        assert!(text.contains("xenon=info"));
        for exclusion in STDERR_VIEW_EXCLUSIONS {
            assert!(text.contains(exclusion));
        }
    }

    #[test]
    fn the_default_journal_filter_widens_the_xenon_crate() {
        let text = default_journal_filter().to_string();
        assert!(text.contains("xenon=debug"));
        assert!(!text.contains("reqwest"));
        assert!(!text.contains("hyper"));
    }

    #[test]
    fn the_journal_stays_wide_when_no_env_filter_names_one() {
        unsafe {
            remove_var("XENON_LOG");
            remove_var("RUST_LOG");
        }
        let text = journal_filter().to_string();
        assert!(text.contains("xenon=debug"));
        assert!(!text.contains("reqwest"));
    }

    #[test]
    fn an_explicit_filter_drives_the_journal_and_the_stderr_view() {
        unsafe { set_var("XENON_LOG", "xenon=trace") };
        let filter = journal_filter();
        let text = filter.to_string();
        assert!(text.contains("xenon=trace"));
        let view = stderr_view(&filter).to_string();
        assert!(view.contains("xenon=trace"));
        for exclusion in STDERR_VIEW_EXCLUSIONS {
            assert!(view.contains(exclusion));
        }
        unsafe { remove_var("XENON_LOG") };
    }

    #[test]
    fn the_exclusion_names_the_helpers_target() {
        let expected = format!("{}=off", crate::cli::output::JOURNAL_TARGET);
        assert!(STDERR_VIEW_EXCLUSIONS.contains(&expected.as_str()));
    }

    #[test]
    fn the_journal_pairs_the_start_and_the_end_of_every_span() {
        let command = "status";
        let run = "abcd1234";
        let repo = "org/repo";
        let lines = journal_lines(move || {
            let _root =
                tracing::info_span!("command", command = %command, run_id = %run).enter();
            let _download = tracing::info_span!("download", repo = %repo).enter();
            tracing::info!("the weights download begins");
        });
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0]["message"], "new");
        assert_eq!(lines[0]["span"]["name"], "command");
        assert_eq!(lines[0]["span"]["command"], "status");
        assert_eq!(lines[0]["span"]["run_id"], "abcd1234");
        assert_eq!(lines[1]["message"], "new");
        assert_eq!(lines[1]["span"]["name"], "download");
        assert_eq!(lines[1]["span"]["repo"], "org/repo");
        assert_eq!(lines[1]["spans"][0]["name"], "command");
        assert_eq!(lines[1]["spans"][0]["command"], "status");
        assert_eq!(lines[2]["message"], "the weights download begins");
        assert_eq!(lines[2]["span"]["name"], "download");
        assert!(
            lines[2]["spans"]
                .as_array()
                .is_some_and(|spans| spans.len() == 2)
        );
        assert_eq!(lines[3]["message"], "close");
        assert_eq!(lines[3]["span"]["name"], "download");
        assert!(lines[3]["time.busy"].is_string());
        assert_eq!(lines[3]["spans"][0]["name"], "command");
        assert_eq!(lines[4]["message"], "close");
        assert_eq!(lines[4]["span"]["name"], "command");
        assert!(lines[4]["time.busy"].is_string());
        assert!(
            lines[4]["spans"]
                .as_array()
                .is_some_and(|spans| spans.is_empty())
        );
    }

    #[test]
    fn a_field_recorded_after_the_span_opens_reaches_the_close_line() {
        let to = "qwen";
        let from = "qwen27b";
        let lines = journal_lines(move || {
            let _switch =
                tracing::info_span!("switch", to = %to, from = tracing::field::Empty).enter();
            tracing::Span::current().record("from", tracing::field::display(from));
        });
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["message"], "new");
        assert_eq!(lines[1]["message"], "close");
        assert_eq!(lines[1]["span"]["to"], "qwen");
        assert_eq!(lines[1]["span"]["from"], "qwen27b");
    }

    #[test]
    fn the_journal_span_events_name_a_start_and_an_end() {
        let events = journal_span_events();
        let shown = format!("{events:?}");
        assert!(shown.contains("FmtSpan::NEW"));
        assert!(shown.contains("FmtSpan::CLOSE"));
        assert!(!shown.contains("ENTER"));
        assert!(!shown.contains("EXIT"));
    }
}
