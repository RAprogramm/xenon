// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The `events` tool's reading: the newest lines of the CLI's own journal,
//! the level and command filters that pick them.
//!
//! The journal is the JSON lines file `xenon` writes on every run, so the
//! agent reads the story of what the CLI did — a failed start, an upgrade,
//! a panic — without a terminal and without reading the whole file.

use std::{fs::read_dir, io::Read};

use crate::{error::AppResult, server::log_dir};

/// The number of journal lines the tool reads by default.
pub(super) const DEFAULT_TAIL: u32 = 50;
/// The largest number of journal lines the tool reads.
pub(super) const MAX_TAIL: u32 = 500;

/// The newest lines of the journal, newest last, or why none can be read.
///
/// The newest daily file wins; a journal that does not exist yet is an empty
/// answer, not a failure.
///
/// # Arguments
///
/// * `tail` — how many of the newest lines to read.
///
/// # Errors
///
/// Returns an error when the log folder or the newest file cannot be read.
pub(super) fn read_tail(tail: u32) -> AppResult<Vec<String>> {
    let dir = log_dir();
    let Some(newest) = newest_journal(&dir)? else {
        return Ok(Vec::new());
    };
    let mut text = String::new();
    std::fs::File::open(newest)?.read_to_string(&mut text)?;
    Ok(text
        .lines()
        .rev()
        .take(tail as usize)
        .map(str::to_string)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect())
}

/// The newest daily journal file, when one exists.
fn newest_journal(dir: &std::path::Path) -> AppResult<Option<std::path::PathBuf>> {
    let entries = read_dir(dir)?;
    let mut files: Vec<std::path::PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("xenon.jsonl."))
        })
        .collect();
    files.sort();
    Ok(files.pop())
}

/// The lines the filters keep: a level threshold and a command name.
///
/// A level names the floor (`info`, `warn`, `error`); a command keeps the
/// lines of one run of `xenon <command>`. An unknown level or a command the
/// lines never mention answers with the empty list rather than a refusal:
/// the agent sees what the journal holds.
#[must_use]
pub(super) fn select(lines: &[String], level: Option<&str>, command: Option<&str>) -> String {
    let threshold = level.map_or(0, |name| match name.to_ascii_lowercase().as_str() {
        "warn" | "warning" => 3,
        "error" => 4,
        _ => 1
    });
    let kept: Vec<&str> = lines
        .iter()
        .map(String::as_str)
        .filter(|line| {
            let level_rank = rank_of(line);
            level_rank >= threshold
                && command.is_none_or(|wanted| line.contains(&format!("\"command\":\"{wanted}\"")))
        })
        .collect();
    kept.join("\n")
}

/// The level of one journal line, by its `"level":"..."` field.
fn rank_of(line: &str) -> u8 {
    if line.contains("\"level\":\"ERROR\"") {
        4
    } else if line.contains("\"level\":\"WARN\"") {
        3
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_TAIL, MAX_TAIL, select};

    const JOURNAL: &str = concat!(
        "{\"timestamp\":\"2026-12-25T10:00:00Z\",\"level\":\"INFO\",\"message\":\"open\",\"target\":\"xenon\",\"span\":{\"command\":\"start\",\"name\":\"command\"}}\n",
        "{\"timestamp\":\"2026-12-25T10:00:01Z\",\"level\":\"WARN\",\"message\":\"a warning\",\"span\":{\"command\":\"start\"}}\n",
        "{\"timestamp\":\"2026-12-25T10:00:02Z\",\"level\":\"ERROR\",\"message\":\"the command failed\",\"code\":\"model_not_found\",\"span\":{\"command\":\"model\"}}\n",
        "{\"timestamp\":\"2026-12-25T10:00:03Z\",\"level\":\"INFO\",\"message\":\"close\",\"span\":{\"command\":\"upgrade\"}}\n"
    );

    fn lines() -> Vec<String> {
        JOURNAL.lines().map(str::to_string).collect()
    }

    #[test]
    fn the_tails_stay_within_the_limits() {
        const { assert!(DEFAULT_TAIL <= MAX_TAIL) };
    }

    #[test]
    fn the_error_filter_keeps_only_the_failures() {
        let body = select(&lines(), Some("error"), None);
        assert_eq!(body.lines().count(), 1);
        assert!(body.contains("model_not_found"));
    }

    #[test]
    fn the_command_filter_keeps_one_runs_lines() {
        let body = select(&lines(), None, Some("start"));
        assert_eq!(body.lines().count(), 2);
        assert!(!body.contains("model_not_found"));
    }

    #[test]
    fn an_unknown_name_answers_with_nothing_rather_than_a_refusal() {
        assert_eq!(select(&lines(), Some("loud"), Some("nope")), "");
        assert_eq!(select(&[], None, None), "");
    }

    /// The journal lines one span writes: its start and its end.
    const SPAN_LINES: &str = concat!(
        "{\"timestamp\":\"2026-12-25T10:00:00Z\",\"level\":\"INFO\",\"message\":\"new\",\"target\":\"xenon\",\"span\":{\"command\":\"start\",\"name\":\"command\"},\"spans\":[]}\n",
        "{\"timestamp\":\"2026-12-25T10:00:01Z\",\"level\":\"INFO\",\"message\":\"close\",\"time.busy\":\"12ms\",\"target\":\"xenon\",\"span\":{\"command\":\"start\",\"name\":\"command\"},\"spans\":[]}\n"
    );

    fn span_lines() -> Vec<String> {
        SPAN_LINES.lines().map(str::to_string).collect()
    }

    #[test]
    fn the_span_start_and_end_lines_pass_the_command_filter() {
        let body = select(&span_lines(), None, Some("start"));
        assert_eq!(body.lines().count(), 2);
    }

    #[test]
    fn the_span_start_and_end_lines_stay_out_of_the_error_filter() {
        assert_eq!(select(&span_lines(), Some("error"), None), "");
    }
}
