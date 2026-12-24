// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The HTTP access-log lines the server log carries: which of them the
//! pretty view drops, and the error an answered-with-a-failure one reads as.

use super::noise::strip_podman_prefix;

/// Whether a content line is a uvicorn access log entry.
pub fn is_access_log(content: &str) -> bool {
    content.starts_with("INFO:") && (content.contains("HTTP/1.1") || content.contains("HTTP/1.0"))
}

/// The HTTP status code of an access log line, if it can be parsed.
pub fn access_log_status_code(content: &str) -> Option<u16> {
    let after_quote = content.split('"').nth(2)?;
    let code_str = after_quote.split_whitespace().next()?;
    code_str.parse().ok()
}

pub fn access_log_error(content: &str) -> Option<String> {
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

#[cfg(test)]
mod tests {
    use super::is_served_request;
    use crate::cli::handlers::pretty_log::entries;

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
    fn served_request_counts_only_success_access_logs() {
        let ok = "2026-12-16T12:53:51.997854218+07:00 stdout F INFO:     169.254.2.1:59640 - \"GET /v1/models HTTP/1.1\" 200 OK";
        let missing = "2026-12-16T12:54:55.584472777+07:00 stdout F INFO:     169.254.2.1:45830 - \"POST /v1/messages?beta=true HTTP/1.1\" 404 Not Found";
        let plain = "serve_api: NPU-only, listening on [::] and 0.0.0.0:8731";
        assert!(is_served_request(ok));
        assert!(!is_served_request(missing));
        assert!(!is_served_request(plain));
    }
}
