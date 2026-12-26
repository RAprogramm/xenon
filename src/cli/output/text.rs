// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The message levels and report lines the CLI prints.
//!
//! Every helper prints its line to the terminal and records the same line in
//! the journal through `tracing`, under [`JOURNAL_TARGET`]. A mirrored record
//! holds the printed text as its message and a `kind` field naming what the
//! line is: [`KIND_HINT`], [`KIND_INFO`], [`KIND_SUCCESS`], or [`KIND_WARN`].
//! A reader classifies the line from the field instead of parsing the prose.
//!
//! The stderr view leaves that target out, so a line the terminal already
//! printed never prints twice (see [`crate::observe`]).

use tracing::{debug, info, warn};

use super::colors::{ColorScheme, LABEL_WIDTH, scheme};

/// The marker for something that works.
pub const MARKER_OK: &str = "●";
/// The marker for something that needs attention.
pub const MARKER_WARN: &str = "▲";
/// The marker for something that failed.
pub const MARKER_ERR: &str = "✖";

/// The journal target every terminal helper records under.
///
/// The helpers print their line to the terminal themselves, so the events
/// carry one target the stderr view can leave out: the reader meets the line
/// once, styled, from the terminal, and the journal keeps every record.
/// [`crate::observe`] names this target among the exclusions of the stderr
/// view.
pub const JOURNAL_TARGET: &str = "xenon::cli::output::text";

/// The kind of a mirrored next-step hint.
pub const KIND_HINT: &str = "hint";
/// The kind of a mirrored line of plain information.
pub const KIND_INFO: &str = "info";
/// The kind of a mirrored line that reports something done.
pub const KIND_SUCCESS: &str = "success";
/// The kind of a mirrored line that reports something to look at.
pub const KIND_WARN: &str = "warn";

/// Print the next-step hint: dim italic, one line, with the example.
///
/// Every command ends with one, so the user always knows what to do next.
/// The journal takes the hint at `debug` under the kind [`KIND_HINT`]: it is a
/// suggestion, not an outcome, and the journal keeps the suggestions only when
/// the filter asks for them.
///
/// # Arguments
///
/// * `text` — the next step, with the example inline.
pub fn hint(text: &str) {
    let colors = scheme();
    println!("{}", colors.colorize("dim italic", text));
    debug!(target: JOURNAL_TARGET, kind = KIND_HINT, "{text}");
}

/// Print the next-step hint on stderr: the JSON mode keeps stdout for the
/// document alone, and the hint travels with the report, not with it.
///
/// The journal takes the hint at `debug` under the kind [`KIND_HINT`], like
/// [`hint`].
///
/// # Arguments
///
/// * `text` — the next step, with the example inline.
pub fn hint_stderr(text: &str) {
    let colors = scheme();
    eprintln!("{}", colors.colorize("dim italic", text));
    debug!(target: JOURNAL_TARGET, kind = KIND_HINT, "{text}");
}

/// Print a line of plain information.
///
/// The journal takes the line at `info` under the kind [`KIND_INFO`], the
/// level the journal keeps by default.
pub fn info(msg: &str) {
    eprintln!("{msg}");
    info!(target: JOURNAL_TARGET, kind = KIND_INFO, "{msg}");
}

/// Print a line that reports something done.
///
/// The journal takes the line at `info` under the kind [`KIND_SUCCESS`]: the
/// confirmations are the story of the run, and the journal is where the story
/// is read after the fact.
///
/// # Arguments
///
/// * `msg` — what happened.
pub fn ok(msg: &str) {
    let colors = scheme();
    eprintln!("{} {msg}", colors.colorize("green", MARKER_OK));
    info!(target: JOURNAL_TARGET, kind = KIND_SUCCESS, "{msg}");
}

/// Print a line that reports something the user should look at.
///
/// The journal takes the line at `warn` under the kind [`KIND_WARN`].
///
/// # Arguments
///
/// * `msg` — what to look at.
pub fn warn(msg: &str) {
    warn_line(msg);
    warn!(target: JOURNAL_TARGET, kind = KIND_WARN, "{msg}");
}

/// Print a warning line on the terminal, without the journal record.
///
/// The voice path installs this as its printer: the voice crate records its
/// own notes through `tracing`, so the printer must not record a second
/// event for the same note.
///
/// # Arguments
///
/// * `msg` — what to look at.
pub fn warn_line(msg: &str) {
    let colors = scheme();
    eprintln!("{} {msg}", colors.colorize("yellow", MARKER_WARN));
}

/// Print a heading of a report.
///
/// # Arguments
///
/// * `colors` — the colors of the terminal.
/// * `title` — the name of the section.
pub fn heading(colors: &ColorScheme, title: &str) {
    println!("{}", colors.colorize("bold", title));
}

/// Print a labeled value with the labels aligned.
///
/// The label is dim, the value keeps the colors the caller gave it.
///
/// # Arguments
///
/// * `label` — the name of the value.
/// * `value` — the value itself.
pub fn field(label: &str, value: &str) {
    field_w(label, value, LABEL_WIDTH);
}

/// Print a labeled value with custom label width.
///
/// # Arguments
///
/// * `label` — the name of the value.
/// * `value` — the value itself.
/// * `width` — the label column width.
pub fn field_w(label: &str, value: &str, width: usize) {
    let colors = scheme();
    println!(
        "  {}  {value}",
        colors.colorize("dim", &format!("{label:<width$}"))
    );
}

/// Print a labeled value with the label in bold.
///
/// # Arguments
///
/// * `colors` — the colors of the terminal.
/// * `label` — the name of the value.
/// * `value` — the value itself.
pub fn bold_field(colors: &ColorScheme, label: &str, value: &str) {
    let padded = format!("{label:<LABEL_WIDTH$}");
    println!("  {}  {value}", colors.colorize("bold", &padded));
}

/// Say how long ago something happened, in the unit that reads best.
///
/// # Arguments
///
/// * `minutes` — the minutes since the moment.
#[must_use]
pub fn ago_text(minutes: u64) -> String {
    match minutes {
        0 => "just now".to_string(),
        1 => "1 minute ago".to_string(),
        2..=59 => format!("{minutes} minutes ago"),
        60..=119 => "1 hour ago".to_string(),
        120..=1439 => format!("{} hours ago", minutes / 60),
        1440..=2879 => "1 day ago".to_string(),
        _ => format!("{} days ago", minutes / 1440)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::Write,
        sync::{Arc, Mutex}
    };

    use serde_json::Value;
    use tracing_subscriber::{
        EnvFilter, Layer as _, fmt::MakeWriter, layer::SubscriberExt, registry
    };

    use super::{
        JOURNAL_TARGET, KIND_HINT, KIND_INFO, KIND_SUCCESS, KIND_WARN, hint, hint_stderr, info,
        ok, warn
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

    /// Run one helper under the journal layer and read the record it wrote.
    fn mirrored(run: impl FnOnce()) -> Value {
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let subscriber = registry().with(
            tracing_subscriber::fmt::layer()
                .json()
                .flatten_event(true)
                .with_writer(Capture(Arc::clone(&bytes)))
                .with_filter(EnvFilter::new("debug"))
        );
        tracing::subscriber::with_default(subscriber, run);
        let line = {
            let written = bytes.lock().expect("the capture lock");
            String::from_utf8_lossy(&written)
                .lines()
                .next()
                .expect("the helper recorded one event")
                .to_string()
        };
        serde_json::from_str(&line).expect("the record is one JSON object")
    }

    #[test]
    fn the_hint_record_carries_the_kind_and_the_text() {
        let record = mirrored(|| hint("load a model: `xenon model use <model>`"));
        assert_eq!(record["kind"], KIND_HINT);
        assert_eq!(record["message"], "load a model: `xenon model use <model>`");
        assert_eq!(record["level"], "DEBUG");
        assert_eq!(record["target"], JOURNAL_TARGET);
    }

    #[test]
    fn the_stderr_hint_record_carries_the_kind_and_the_text() {
        let record = mirrored(|| hint_stderr("check the status: `xenon status`"));
        assert_eq!(record["kind"], KIND_HINT);
        assert_eq!(record["message"], "check the status: `xenon status`");
        assert_eq!(record["level"], "DEBUG");
    }

    #[test]
    fn the_information_record_carries_the_kind_and_the_text() {
        let record = mirrored(|| info("the server is starting"));
        assert_eq!(record["kind"], KIND_INFO);
        assert_eq!(record["message"], "the server is starting");
        assert_eq!(record["level"], "INFO");
    }

    #[test]
    fn the_success_record_carries_the_kind_and_the_text() {
        let record = mirrored(|| ok("the server is up"));
        assert_eq!(record["kind"], KIND_SUCCESS);
        assert_eq!(record["message"], "the server is up");
        assert_eq!(record["level"], "INFO");
    }

    #[test]
    fn the_warning_record_carries_the_kind_and_the_text() {
        let record = mirrored(|| warn("the disk is nearly full"));
        assert_eq!(record["kind"], KIND_WARN);
        assert_eq!(record["message"], "the disk is nearly full");
        assert_eq!(record["level"], "WARN");
    }

    #[test]
    fn the_kinds_name_four_distinct_records() {
        let kinds = [KIND_HINT, KIND_INFO, KIND_SUCCESS, KIND_WARN];
        let unique: std::collections::HashSet<&str> = kinds.iter().copied().collect();
        assert_eq!(unique.len(), kinds.len());
    }
}
