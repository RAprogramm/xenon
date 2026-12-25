// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The message levels and report lines the CLI prints.

use super::colors::{ColorScheme, LABEL_WIDTH, scheme};

/// The marker for something that works.
pub const MARKER_OK: &str = "●";
/// The marker for something that needs attention.
pub const MARKER_WARN: &str = "▲";
/// The marker for something that failed.
pub const MARKER_ERR: &str = "✖";

/// Print the next-step hint: dim italic, one line, with the example.
///
/// Every command ends with one, so the user always knows what to do next.
///
/// # Arguments
///
/// * `text` — the next step, with the example inline.
pub fn hint(text: &str) {
    let colors = scheme();
    println!("{}", colors.colorize("dim italic", text));
}

/// Print the next-step hint on stderr: the JSON mode keeps stdout for the
/// document alone, and the hint travels with the report, not with it.
///
/// # Arguments
///
/// * `text` — the next step, with the example inline.
pub fn hint_stderr(text: &str) {
    let colors = scheme();
    eprintln!("{}", colors.colorize("dim italic", text));
}

/// Print a line of plain information.
pub fn info(msg: &str) {
    eprintln!("{msg}");
}

/// Print a line that reports something done.
///
/// # Arguments
///
/// * `msg` — what happened.
pub fn ok(msg: &str) {
    let colors = scheme();
    eprintln!("{} {msg}", colors.colorize("green", MARKER_OK));
}

/// Print a line that reports something the user should look at.
///
/// # Arguments
///
/// * `msg` — what to look at.
pub fn warn(msg: &str) {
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
