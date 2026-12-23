// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The log the widget shows: the startup head of the newest log file and its
//! recent events, without the per-request lines.

use std::io::{Read, Seek, SeekFrom};

use crate::{cli::handlers::log::newest_log_path, error::AppResult, server};

/// How many bytes of the newest log the head of the widget file reads: the
/// whole startup block of the server lives at the head of the log.
const LOG_HEAD_BYTES: usize = 65_536;
/// How many bytes of the newest log the tail of the widget file carries: the
/// recent events of the server.
const LOG_TAIL_BYTES: usize = 8_192;
/// The per-request metric line: the status rows carry its rates and
/// counters, so the widget log drops it entirely.
const METRIC_PREFIX: &str = "serve_api: mtp";
/// The per-request lines that repeat for every request: the widget file
/// drops them entirely.
const REPEATED_PREFIXES: [&str; 6] = [
    "head last row:",
    "joint heads:",
    "flash_serve: req",
    "flash_serve: grammar:",
    "kv pool: the region",
    "kv pool: moved"
];

/// The name of the newest log file and the widget's log text: the whole
/// startup block of the server plus the events between the requests — the
/// per-request metric lines go, the status rows carry what they repeat.
///
/// # Errors
///
/// Returns an error when the newest log cannot be read.
pub fn log_for_widget() -> AppResult<(String, String)> {
    let Some(path) = newest_log_path(&server::log_dir())? else {
        return Ok((String::new(), String::new()));
    };
    let name = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().to_string());
    let mut file = std::fs::File::open(&path)?;
    let len = file.metadata()?.len();
    if len <= (LOG_HEAD_BYTES + LOG_TAIL_BYTES) as u64 {
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        return Ok((name, String::from_utf8_lossy(&bytes).to_string()));
    }
    let head = read_head(&mut file)?;
    let tail = read_tail(&mut file)?;
    Ok((name, format!("{head}{tail}")))
}

/// The startup block of the log: its head, cut before the first per-request
/// metric line.
fn read_head(file: &mut std::fs::File) -> AppResult<String> {
    file.seek(SeekFrom::Start(0))?;
    let mut window = vec![0u8; LOG_HEAD_BYTES];
    let read = file.read(&mut window)?;
    window.truncate(read);
    let mut text = String::from_utf8_lossy(&window).to_string();
    if read >= LOG_HEAD_BYTES
        && let Some(at) = text.rfind('\n')
    {
        text.truncate(at + 1);
    }
    let mut head = String::new();
    for line in text.lines() {
        if line.starts_with(METRIC_PREFIX) {
            break;
        }
        if REPEATED_PREFIXES
            .iter()
            .any(|prefix| line.starts_with(prefix))
        {
            continue;
        }
        head.push_str(line);
        head.push('\n');
    }
    Ok(head)
}

/// The recent events of the log: its tail without the per-request lines —
/// the status rows already carry the rates and counters those lines repeat,
/// so the widget log keeps only what happens between the requests.
fn read_tail(file: &mut std::fs::File) -> AppResult<String> {
    file.seek(SeekFrom::End(
        -i64::try_from(LOG_TAIL_BYTES).unwrap_or(i64::MAX)
    ))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let mut text = String::from_utf8_lossy(&bytes).to_string();
    if let Some(at) = text.find('\n') {
        text.drain(..=at);
    }
    let mut tail = String::new();
    for line in text.lines() {
        if line.starts_with(METRIC_PREFIX) {
            continue;
        }
        if REPEATED_PREFIXES
            .iter()
            .any(|prefix| line.starts_with(prefix))
        {
            continue;
        }
        tail.push_str(line);
        tail.push('\n');
    }
    Ok(tail)
}
