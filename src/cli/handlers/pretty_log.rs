// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Pretty log formatting: strip the podman noise, keep only the useful
//! information and mark every line with a level so the widget can colour it.

use self::{
    access_log::{access_log_error, access_log_status_code, is_access_log},
    noise::{is_noise, podman_time, strip_podman_prefix}
};
use crate::cli::output::{MARKER_ERR, MARKER_OK, MARKER_WARN};

mod access_log;
mod noise;

pub use access_log::is_served_request;

/// The level of a single log line: drives colour in the widget and the
/// terminal.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Level {
    #[default]
    Muted,
    Info,
    Success,
    Warning,
    Error
}

/// One formatted log line: the level plus the text ready to display.
#[derive(Clone, Debug)]
pub struct Entry {
    pub level: Level,
    pub text:  String
}

/// Format every line of the raw log with a one-character level prefix, so a
/// widget can colour each line without re-parsing it.
///
/// # Arguments
///
/// * `raw` — the raw log text as written by the container runtime.
#[must_use]
pub fn format_for_widget(raw: &str) -> String {
    let mut out = String::new();
    for line in raw.lines() {
        if let Some(entry) = format_line(line) {
            if !out.is_empty() {
                out.push('\n');
            }
            let prefix = match entry.level {
                Level::Error => format!("{MARKER_ERR} "),
                Level::Warning => format!("{MARKER_WARN} "),
                Level::Success => format!("{MARKER_OK} "),
                Level::Info => "• ".to_string(),
                Level::Muted => "  ".to_string()
            };
            out.push_str(&prefix);
            out.push_str(&entry.text);
        }
    }
    out
}

/// Format every line of the raw log, returning the kept entries in order.
///
/// # Arguments
///
/// * `raw` — the raw log text as written by the container runtime.
#[must_use]
pub fn entries(raw: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    for line in raw.lines() {
        if let Some(entry) = format_line(line) {
            out.push(entry);
        }
    }
    out
}

/// Format every line of the raw log, keeping the full text of each kept
/// line. The journal wraps long lines itself, so it reads with this
/// instead of [`entries`], which trims long lines for the terminal.
///
/// # Arguments
///
/// * `raw` — the raw log text as written by the container runtime.
#[must_use]
pub fn entries_whole(raw: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    for line in raw.lines() {
        if let Some(entry) = format_line_whole(line) {
            out.push(entry);
        }
    }
    out
}

/// Format one raw log line, or `None` when it is pure noise that should be
/// dropped.
///
/// # Arguments
///
/// * `line` — one raw log line, as written by the container runtime.
///
/// # Notes
///
/// - Drop the podman prefix `<time> <stream> F ` when present.
/// - ---- Noise: drop entirely -------------------------------------------
/// - ---- Access logs: drop successful ones, keep errors -----------------
/// - ---- Levels ---------------------------------------------------------
#[must_use]
pub fn format_line(line: &str) -> Option<Entry> {
    format_entry(line, true)
}

/// Format one raw log line, keeping its full text.
///
/// # Arguments
///
/// * `line` — one raw log line, as written by the container runtime.
#[must_use]
pub fn format_line_whole(line: &str) -> Option<Entry> {
    format_entry(line, false)
}

fn format_entry(line: &str, trim: bool) -> Option<Entry> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let stamp = podman_time(trimmed);
    let content = strip_podman_prefix(trimmed);
    if is_noise(content) {
        return None;
    }
    if is_access_log(content) {
        if access_log_status_code(content).is_some_and(|code| code < 400) {
            return None;
        }
        if let Some(error) = access_log_error(content) {
            return Some(Entry {
                level: Level::Error,
                text:  error
            });
        }
    }
    let level = level_of(content);
    let text = if trim {
        shorten(content)
    } else {
        content.to_string()
    };
    let text = if stamp.is_empty() {
        text
    } else {
        format!("{stamp} {text}")
    };
    Some(Entry {
        level,
        text
    })
}

/// The level of a content line.
///
/// # Notes
///
/// - Successful startup / readiness.
fn level_of(content: &str) -> Level {
    let c = content;
    if c.contains("ERROR") || c.contains("Traceback") {
        return Level::Error;
    }
    if c.contains("WARNING") || c.to_lowercase().contains("warn") {
        return Level::Warning;
    }
    if c.contains("no room") || c.contains("forgot") {
        return Level::Warning;
    }
    if c.contains("startup complete")
        || c.contains("shutdown complete")
        || c.contains("READY")
        || c.contains("listening on")
    {
        return Level::Success;
    }
    if c.contains("Shutting down") || c.contains("stopped") {
        return Level::Warning;
    }
    Level::Info
}

/// Shorten a line for the widget: keep the source prefix, drop the noise.
///
/// # Notes
///
/// - Keep `source: message` shape when present.
fn shorten(content: &str) -> String {
    if let Some((source, message)) = content.split_once(": ") {
        let message = trim_long(message);
        if message.is_empty() {
            return source.to_string();
        }
        return format!("{source}: {message}");
    }
    trim_long(content)
}

/// Cut overly long lines to a readable size.
///
/// The cut lands on a character boundary, so a multibyte character that
/// straddles the limit is dropped whole instead of panicking the slice.
fn trim_long(text: &str) -> String {
    const MAX: usize = 120;
    if text.len() <= MAX {
        return text.to_string();
    }
    let mut end = MAX - 1;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

#[cfg(test)]
mod tests {
    use super::{Level, entries, entries_whole, trim_long};

    /// The kept entry texts of the raw log, one per line — what the pretty
    /// view shows, minus the colours.
    fn pretty(raw: &str) -> String {
        entries(raw)
            .into_iter()
            .map(|entry| entry.text)
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn keeps_startup_complete() {
        let raw = "2026-12-16T12:53:51.206926285+07:00 stderr F INFO:     Application startup complete.\n";
        let out = pretty(raw);
        assert_ne!(out, "");
        assert!(out.contains("startup complete"));
    }

    #[test]
    fn keeps_readiness() {
        let raw = "2026-12-16T12:53:49.635599169+07:00 stdout F READY hidden 1024 layers 24 order c8 threads 8\n";
        let out = pretty(raw);
        assert!(out.contains("READY"));
    }

    #[test]
    fn keeps_errors_red() {
        let raw = "2026-12-16T12:53:51.000000000+07:00 stderr F ERROR: something failed\n";
        let out = pretty(raw);
        assert!(out.contains("ERROR"));
    }

    #[test]
    fn plain_lines_pass_through() {
        let raw = "serve_api: NPU-only, listening on [::] and 0.0.0.0:8731\n";
        let out = pretty(raw);
        assert!(out.contains("listening on"));
    }

    #[test]
    fn trim_long_cuts_on_a_char_boundary() {
        let text = format!("{}→tail", "a".repeat(118));
        let out = trim_long(&text);
        assert!(out.ends_with('…'));
        assert_eq!(out.chars().count(), 119);
    }

    #[test]
    fn whole_entries_keep_the_full_line() {
        let raw = format!(
            "2026-12-16T12:53:51.000000000+07:00 stdout F serve_api: {}\n",
            "b".repeat(200)
        );
        let whole = entries_whole(&raw);
        assert_eq!(whole.len(), 1);
        assert_eq!(
            whole[0].text,
            format!("12:53:51 serve_api: {}", "b".repeat(200))
        );
        assert!(!whole[0].text.ends_with('…'));
    }

    #[test]
    fn pretty_survives_multibyte_truncation() {
        let raw = format!(
            "2026-12-16T12:53:51.000000000+07:00 stdout F serve_api: {}→tail\n",
            "a".repeat(118)
        );
        let out = pretty(&raw);
        assert_eq!(out, format!("12:53:51 serve_api: {}…", "a".repeat(118)));
    }

    #[test]
    fn the_clock_of_the_line_heads_its_text() {
        let raw = "2026-12-16T12:53:46.000000000+07:00 stderr F kv pool: no room for 1 position\n";
        let entries = entries(raw);
        assert_eq!(entries[0].text, "12:53:46 kv pool: no room for 1 position");
        assert_eq!(entries[0].level, Level::Warning);
    }

    #[test]
    fn a_line_without_a_clock_keeps_no_stamp() {
        let entries = entries("serve_api: listening on 8731");
        assert_eq!(entries[0].text, "serve_api: listening on 8731");
    }
}
