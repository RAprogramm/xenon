// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The message levels and report lines the CLI prints.
//!
//! Every helper prints its line to the terminal and records the same line in
//! the journal through `tracing`, under [`JOURNAL_TARGET`]. The stderr view
//! of the journal leaves that target out (see [`crate::observe`]), so a line
//! the terminal already printed never prints twice.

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

/// Print the next-step hint: dim italic, one line, with the example.
///
/// Every command ends with one, so the user always knows what to do next.
/// The journal takes the hint at `debug`: it is a suggestion, not an outcome,
/// and the journal keeps the suggestions only when the filter asks for them.
///
/// # Arguments
///
/// * `text` — the next step, with the example inline.
pub fn hint(text: &str) {
    let colors = scheme();
    println!("{}", colors.colorize("dim italic", text));
    debug!(target: JOURNAL_TARGET, "{text}");
}

/// Print the next-step hint on stderr: the JSON mode keeps stdout for the
/// document alone, and the hint travels with the report, not with it.
///
/// The journal takes the hint at `debug`, like [`hint`].
///
/// # Arguments
///
/// * `text` — the next step, with the example inline.
pub fn hint_stderr(text: &str) {
    let colors = scheme();
    eprintln!("{}", colors.colorize("dim italic", text));
    debug!(target: JOURNAL_TARGET, "{text}");
}

/// Print a line of plain information.
///
/// The journal takes the line at `info`, the level the journal keeps by
/// default.
pub fn info(msg: &str) {
    eprintln!("{msg}");
    info!(target: JOURNAL_TARGET, "{msg}");
}

/// Print a line that reports something done.
///
/// The journal takes the line at `info`: the confirmations are the story of
/// the run, and the journal is where the story is read after the fact.
///
/// # Arguments
///
/// * `msg` — what happened.
pub fn ok(msg: &str) {
    let colors = scheme();
    eprintln!("{} {msg}", colors.colorize("green", MARKER_OK));
    info!(target: JOURNAL_TARGET, "{msg}");
}

/// Print a line that reports something the user should look at.
///
/// The journal takes the line at `warn`.
///
/// # Arguments
///
/// * `msg` — what to look at.
pub fn warn(msg: &str) {
    warn_line(msg);
    warn!(target: JOURNAL_TARGET, "{msg}");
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
