// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Pretty log formatting: strip the podman noise, keep only the useful
//! information and mark every line with a level so the widget can colour it.

use crate::cli::output::{MARKER_ERR, MARKER_OK, MARKER_WARN};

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
    Some(Entry {
        level,
        text
    })
}

/// Strip the `<time> <stream> F ` prefix from a podman log line.
///
/// When the line has no podman prefix, it is returned as-is.
fn strip_podman_prefix(line: &str) -> &str {
    let mut fields = line.splitn(4, ' ');
    let (Some(_), Some(_), Some("F"), Some(rest)) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return line;
    };
    rest
}

/// Whether a line is pure noise that should never be shown.
///
/// # Notes
///
/// - The container runtime warning about OOM score adjustment.
/// - Halogen checking every model file against its record (once per model,
///   repeated at every start — pure noise).
/// - The NPU stall watchdog notice — one-off, not useful in the widget.
/// - NPU API registration lines carry a long bucket list that is noise.
/// - Uvicorn lifecycle boilerplate that adds nothing beyond "started/stopped".
fn is_noise(content: &str) -> bool {
    let c = content;
    if c.contains("oom_score_adj") {
        return true;
    }
    if c.contains("files checked against this image's record") {
        return true;
    }
    if c.contains("stall watchdog on") {
        return true;
    }
    if c.contains("buckets u0") || c.contains("queues on the NPU engine") {
        return true;
    }
    if c.contains("Started server process")
        || c.contains("Waiting for application startup")
        || c.contains("Waiting for application shutdown")
        || c.contains("Finished server process")
    {
        return true;
    }
    false
}

/// Whether a content line is a uvicorn access log entry.
fn is_access_log(content: &str) -> bool {
    content.starts_with("INFO:") && (content.contains("HTTP/1.1") || content.contains("HTTP/1.0"))
}

/// The HTTP status code of an access log line, if it can be parsed.
fn access_log_status_code(content: &str) -> Option<u16> {
    let after_quote = content.split('"').nth(2)?;
    let code_str = after_quote.split_whitespace().next()?;
    code_str.parse().ok()
}

fn access_log_error(content: &str) -> Option<String> {
    if !is_access_log(content) {
        return None;
    }
    let code = access_log_status_code(content)?;
    if code < 400 {
        return None;
    }
    let path = content
        .split('"')
        .nth(1)?
        .split_whitespace()
        .nth(1)
        .unwrap_or("")
        .to_string();
    Some(format!("HTTP {code} {path} — {}", status_phrase(code)))
}

/// Whether a raw log line is a served request: an access log whose status
/// says the request succeeded.
///
/// The pretty view drops these lines, so the summary counts them from the
/// raw log with the same pattern `format_line` uses to drop them.
#[must_use]
pub fn is_served_request(line: &str) -> bool {
    let content = strip_podman_prefix(line.trim());
    is_access_log(content) && access_log_status_code(content).is_some_and(|code| code < 400)
}

/// The human phrase for an HTTP status code.
const fn status_phrase(code: u16) -> &'static str {
    match code {
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ if code >= 500 => "Server Error",
        _ if code >= 400 => "Client Error",
        _ => "Error"
    }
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
    if c.contains("WARNING") {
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
    use super::*;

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
    fn drops_oom_score_adj_noise() {
        let raw = "2026-12-16T12:53:46.155294346+07:00 stderr F halogen: oom_score_adj 200 -> 500: if the host runs out of memory\n";
        assert_eq!(pretty(raw), "");
    }

    #[test]
    fn drops_file_check_noise() {
        let raw = "2026-12-16T12:53:48.430958571+07:00 stdout F halogen npu: decider-0.8b: 32 files checked against this image's record\n";
        assert_eq!(pretty(raw), "");
    }

    #[test]
    fn drops_buckets_noise() {
        let raw = "2026-12-16T12:53:51.006549857+07:00 stdout F npu_api: decider-0.8b on the NPU engine at 127.0.0.1:8740 (buckets u0, u1, u10; contexts 4)\n";
        assert_eq!(pretty(raw), "");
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
    fn drops_successful_access_logs() {
        let raw = "2026-12-16T12:53:51.997854218+07:00 stdout F INFO:     169.254.2.1:59640 - \"GET /v1/models HTTP/1.1\" 200 OK\n";
        assert_eq!(pretty(raw), "");
    }

    #[test]
    fn keeps_error_access_logs() {
        let raw = "2026-12-16T12:54:55.584472777+07:00 stdout F INFO:     169.254.2.1:45830 - \"POST /v1/messages?beta=true HTTP/1.1\" 404 Not Found\n";
        let out = pretty(raw);
        assert_ne!(out, "");
        assert!(out.contains("404"));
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
        assert_eq!(whole[0].text, format!("serve_api: {}", "b".repeat(200)));
        assert!(!whole[0].text.ends_with('…'));
    }

    #[test]
    fn pretty_survives_multibyte_truncation() {
        let raw = format!(
            "2026-12-16T12:53:51.000000000+07:00 stdout F serve_api: {}→tail\n",
            "a".repeat(118)
        );
        let out = pretty(&raw);
        assert_eq!(out, format!("serve_api: {}…", "a".repeat(118)));
    }

    #[test]
    fn served_request_counts_only_success_access_logs() {
        let ok = "2026-12-16T12:53:51.997854218+07:00 stdout F INFO:     169.254.2.1:59640 - \"GET /v1/models HTTP/1.1\" 200 OK";
        let missing = "2026-12-16T12:54:55.584472777+07:00 stdout F INFO:     169.254.2.1:45830 - \"POST /v1/messages?beta=true HTTP/1.1\" 404 Not Found";
        let plain = "serve_api: NPU-only, listening on [::] and 0.0.0.0:8731";
        assert!(is_served_request(ok));
        assert!(!is_served_request(missing));
        assert!(!is_served_request(plain));
    }
}
