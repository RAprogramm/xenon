// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The `logs` tool's reading: the newest lines of the server container log
//! and the level filter that picks them.

use crate::{
    cli::handlers::pretty_log::{self, Level},
    podman::podman_output_async,
    registry::MAIN_CONTAINER
};

/// The number of log lines the log tool reads by default.
pub(super) const DEFAULT_LOG_TAIL: u32 = 50;
/// The largest number of log lines the log tool reads.
pub(super) const MAX_LOG_TAIL: u32 = 500;

/// The newest lines of the server container log, or why they cannot be read.
pub(super) async fn read(tail: u32) -> Result<String, String> {
    let output = podman_output_async(&["logs", "--tail", &tail.to_string(), MAIN_CONTAINER])
        .await
        .map_err(|error| format!("the server log is not readable: {error}"))?;
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!(
            "the server log is not readable — {reason} Run `xenon start` to bring the server up."
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The lines the level filter keeps; every line when no level is named.
///
/// # Errors
///
/// Returns a message when the level is not one of `info`, `warn`, `error`.
pub(super) fn select(raw: &str, level: Option<&str>) -> Result<String, String> {
    let Some(level) = level else {
        return Ok(raw.trim_end().to_string());
    };
    let wanted = level.to_ascii_lowercase();
    let threshold = match wanted.as_str() {
        "info" => Level::Info,
        "warn" | "warning" => Level::Warning,
        "error" => Level::Error,
        other => {
            return Err(format!(
                "unknown level {other:?} — name one: info, warn, error"
            ));
        }
    };
    let kept: Vec<&str> = raw
        .lines()
        .filter(|line| {
            pretty_log::format_line(line.trim_end())
                .is_some_and(|entry| rank(entry.level) >= rank(threshold))
        })
        .collect();
    Ok(kept.join("\n"))
}

/// The place of a level in the filter order, quietest first.
const fn rank(level: Level) -> u8 {
    match level {
        Level::Muted => 0,
        Level::Info => 1,
        Level::Success => 2,
        Level::Warning => 3,
        Level::Error => 4
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_LOG_TAIL, MAX_LOG_TAIL, select};

    #[test]
    fn the_tails_stay_within_the_limits() {
        const { assert!(DEFAULT_LOG_TAIL <= MAX_LOG_TAIL) };
    }

    #[test]
    fn the_log_filter_keeps_a_level_and_drops_the_noise() {
        let raw = concat!(
            "2026-12-16T12:53:51.997854218+07:00 stdout F INFO:     169.254.2.1:59640 - \"GET /v1/models HTTP/1.1\" 200 OK\n",
            "2026-12-16T12:53:51.000000000+07:00 stdout F ERROR: something failed\n",
            "2026-12-16T12:53:51.000000000+07:00 stdout F WARNING: low memory\n",
            "2026-12-16T12:53:46.155294346+07:00 stderr F halogen: oom_score_adj 200 -> 500: if the host runs out of memory"
        );
        let errors = select(raw, Some("error")).expect("the error level");
        assert!(errors.contains("ERROR: something failed"));
        assert!(!errors.contains("low memory"));
        let warned = select(raw, Some("warn")).expect("the warn level");
        assert!(warned.contains("low memory"));
        assert!(warned.contains("ERROR"));
        assert!(!warned.contains("oom_score_adj"));
        assert!(!warned.contains("200 OK"));
        let every = select(raw, None).expect("no filter");
        assert!(every.contains("oom_score_adj"));
        assert!(select(raw, Some("loud")).is_err());
    }
}
