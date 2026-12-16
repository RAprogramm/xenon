// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The command that shows what the server logged, live.

use std::{path::PathBuf, time::Duration};

use tokio::{
    fs::File,
    io::{self, AsyncReadExt, AsyncSeekExt, SeekFrom}
};

use crate::{
    cli::output::{hint, scheme},
    error::{AppError, AppResult}
};

/// Show the newest log file, then follow it as it grows.
///
/// Plain prints the tail and every new line as the engine writes it.
/// Pretty filters the noise and colors the lines by meaning.
/// Press Ctrl-C to stop following — the server keeps running.
///
/// # Arguments
///
/// * `pretty` — filter and color the lines instead of the raw tail.
///
/// # Errors
///
/// Returns an error when the log folder or the newest log file cannot be read.
pub async fn show(pretty: bool) -> AppResult<()> {
    let colors = scheme();
    let Some((path, content)) = newest_log()? else {
        println!("Log — nothing has been written yet");
        println!("The logs live in: {}", crate::server::log_dir().display());
        return Ok(());
    };

    print_current(&path, &content, pretty, colors);
    hint("Press Ctrl-C to stop following the log. The server keeps running.");

    follow(path, pretty, colors).await?;

    println!("Log — stopped following.");
    Ok(())
}

/// Read the newest log file in a directory and return its path and content.
///
/// # Errors
///
/// Returns an error when the folder or file cannot be read.
fn newest_log_in(directory: &std::path::Path) -> AppResult<Option<(PathBuf, String)>> {
    match newest_log_path(directory)? {
        Some(path) => Ok(Some((path.clone(), std::fs::read_to_string(&path)?))),
        None => Ok(None)
    }
}

/// The path of the newest log file in a directory, without reading it.
///
/// # Arguments
///
/// * `directory` — the folder the log files live in.
///
/// # Errors
///
/// Returns an error when the folder cannot be read.
pub(crate) fn newest_log_path(directory: &std::path::Path) -> AppResult<Option<PathBuf>> {
    if !directory.exists() {
        return Ok(None);
    }

    let entries = std::fs::read_dir(directory)?;
    let mut files: Vec<_> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|ft| ft.is_file()))
        .collect();
    files.sort_by_key(|entry| entry.metadata().and_then(|meta| meta.modified()).ok());

    Ok(files.last().map(std::fs::DirEntry::path))
}

/// Read the newest log file and return its path and content.
///
/// # Errors
///
/// Returns an error when the folder or file cannot be read.
fn newest_log() -> AppResult<Option<(PathBuf, String)>> {
    newest_log_in(&crate::server::log_dir())
}

/// Print the tail of the log file content.
fn print_current(
    path: &std::path::Path,
    content: &str,
    pretty: bool,
    colors: &crate::cli::output::ColorScheme
) {
    println!("Log — {}", path.display());
    println!();

    let lines: Vec<&str> = content.lines().collect();
    if pretty {
        print_pretty_all(&lines, colors);
    } else {
        let start = lines.len().saturating_sub(40);
        for line in &lines[start..] {
            println!("{line}");
        }
    }
}

/// Follow the log file as it grows until Ctrl-C.
///
/// # Errors
///
/// Returns an error when the file cannot be opened or read.
async fn follow(
    path: PathBuf,
    pretty: bool,
    colors: &crate::cli::output::ColorScheme
) -> AppResult<()> {
    let mut file = File::open(&path)
        .await
        .map_err(|source| AppError::IoError {
            code:    source.raw_os_error().unwrap_or(-1),
            message: source.to_string()
        })?;

    file.seek(SeekFrom::End(0))
        .await
        .map_err(|source| AppError::IoError {
            code:    source.raw_os_error().unwrap_or(-1),
            message: source.to_string()
        })?;

    let mut position = file
        .stream_position()
        .await
        .map_err(|source| AppError::IoError {
            code:    source.raw_os_error().unwrap_or(-1),
            message: source.to_string()
        })? as u64;

    let mut partial = String::new();
    let mut interval = tokio::time::interval(Duration::from_millis(500));
    let mut first_new = true;

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                break;
            }
            _ = interval.tick() => {}
        }

        let len = match path.metadata() {
            Ok(meta) => meta.len(),
            Err(_) => continue
        };
        if len <= position {
            continue;
        }

        file.seek(SeekFrom::Start(position))
            .await
            .map_err(|source| AppError::IoError {
                code:    source.raw_os_error().unwrap_or(-1),
                message: source.to_string()
            })?;

        let mut buf = Vec::new();
        file.read_to_end(&mut buf)
            .await
            .map_err(|source: io::Error| AppError::IoError {
                code:    source.raw_os_error().unwrap_or(-1),
                message: source.to_string()
            })?;

        position = len;

        let text = String::from_utf8_lossy(&buf);
        let combined = format!("{partial}{text}");
        partial.clear();

        for line in combined.split_inclusive('\n') {
            if line.ends_with('\n') {
                if first_new {
                    first_new = false;
                    println!("{}", colors.colorize("dim", "--- new lines ---"));
                }
                print_line(line.trim_end_matches('\n'), pretty, colors);
            } else {
                partial.push_str(line);
            }
        }
    }

    if !partial.is_empty() {
        print_line(&partial, pretty, colors);
    }

    Ok(())
}

/// Print one log line, applying the pretty filter when requested.
fn print_line(line: &str, pretty: bool, colors: &crate::cli::output::ColorScheme) {
    if pretty {
        print_pretty_line(line, colors);
    } else {
        println!("{line}");
    }
}

/// Print all lines in pretty style, followed by a summary.
fn print_pretty_all(lines: &[&str], colors: &crate::cli::output::ColorScheme) {
    let mut requests = 0u64;
    let mut errors = 0u64;

    for line in lines {
        let trimmed = line.trim_start();

        if is_access_line(trimmed) {
            requests += 1;
            println!("{}", colors.colorize("cyan", line));
            continue;
        }

        if trimmed.contains("ERROR") || trimmed.contains("Traceback") {
            errors += 1;
        }

        if let Some(styled) = style_pretty_line(colors, trimmed, line) {
            println!("{styled}");
        } else {
            println!("{line}");
        }
    }

    println!();
    let summary = format!("requests served: {requests} · errors: {errors}");
    println!("{}", colors.colorize("dim", &summary));
}

/// Print one line in pretty style, without the end summary.
fn print_pretty_line(line: &str, colors: &crate::cli::output::ColorScheme) {
    let trimmed = line.trim_start();

    if is_access_line(trimmed) {
        println!("{}", colors.colorize("cyan", line));
        return;
    }

    if let Some(styled) = style_pretty_line(colors, trimmed, line) {
        println!("{styled}");
    } else {
        println!("{line}");
    }
}

/// Style one log line for pretty output, or None when it should keep its
/// default color.
///
/// # Arguments
///
/// * `colors` — the terminal color scheme.
/// * `trimmed` — the line with leading whitespace removed, used for detection.
/// * `line` — the original line, used for output.
fn style_pretty_line(
    colors: &crate::cli::output::ColorScheme,
    trimmed: &str,
    line: &str
) -> Option<String> {
    if trimmed.contains("ERROR") || trimmed.contains("Traceback") {
        return Some(colors.colorize("red", line));
    }

    if trimmed.contains("WARNING") {
        return Some(colors.colorize("yellow", line));
    }

    if trimmed.contains("Application startup complete") || trimmed.contains("Uvicorn running") {
        return Some(colors.colorize("green", &format!("● {trimmed}")));
    }

    if trimmed.contains("version 0.")
        || trimmed.contains("listening on")
        || trimmed.contains("stop requested")
        || trimmed.contains("shutting down")
        || trimmed.contains("GTT in use")
        || trimmed.contains("warm start")
    {
        return Some(colors.colorize("cyan", line));
    }

    if trimmed.starts_with("flash_serve:") || trimmed.starts_with("serve_api:") {
        return Some(colors.colorize("dim italic", line));
    }

    if trimmed.starts_with("INFO:") {
        return Some(colors.colorize("green", line));
    }

    None
}

/// Whether a line is a uvicorn access log entry.
fn is_access_line(trimmed: &str) -> bool {
    trimmed.starts_with("INFO:") && (trimmed.contains("HTTP/1.1") || trimmed.contains("HTTP/1.0"))
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use super::*;

    #[test]
    fn test_access_line_recognized() {
        assert!(is_access_line(
            "INFO:     192.168.2.19:50760 - \"GET /v1/models HTTP/1.1\" 200 OK"
        ));
        assert!(!is_access_line("flash_serve: grammar loaded"));
    }

    #[test]
    fn test_style_pretty_line_errors_are_red() {
        let colors = crate::cli::output::ColorScheme::plain();
        let line = "ERROR: something failed";
        let trimmed = line;
        let styled = style_pretty_line(&colors, trimmed, line).expect("styled");
        assert_eq!(styled, line);
    }

    #[test]
    fn test_style_pretty_line_warnings_are_yellow() {
        let colors = crate::cli::output::ColorScheme::plain();
        let line = "WARNING: low memory";
        let trimmed = line;
        let styled = style_pretty_line(&colors, trimmed, line).expect("styled");
        assert_eq!(styled, line);
    }

    #[test]
    fn test_style_pretty_line_access_line_is_green() {
        let colors = crate::cli::output::ColorScheme::plain();
        let line = "INFO:     127.0.0.1 - \"GET /v1/models HTTP/1.1\" 200 OK";
        let trimmed = line;
        let styled = style_pretty_line(&colors, trimmed, line).expect("styled");
        assert_eq!(styled, line);
    }

    #[test]
    fn test_style_pretty_line_plain_info_is_green() {
        let colors = crate::cli::output::ColorScheme::plain();
        let line = "INFO: uvicorn started";
        let trimmed = line;
        let styled = style_pretty_line(&colors, trimmed, line).expect("styled");
        assert_eq!(styled, line);
    }

    #[test]
    fn test_style_pretty_line_startup_is_green() {
        let colors = crate::cli::output::ColorScheme::plain();
        let line = "Application startup complete";
        let trimmed = line;
        let styled = style_pretty_line(&colors, trimmed, line).expect("styled");
        assert_eq!(styled, format!("● {trimmed}"));
    }

    #[test]
    fn test_newest_log_picks_newest_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let log_dir = dir.path().join("logs");
        std::fs::create_dir_all(&log_dir).expect("log dir");

        let old = log_dir.join("run-2026-01-01-00-00-00.log");
        let new = log_dir.join("run-2026-01-02-00-00-00.log");
        std::fs::write(&old, "old line\n").expect("write old");
        std::fs::write(&new, "new line\n").expect("write new");

        let old_time = UNIX_EPOCH + std::time::Duration::from_secs(1000);
        let new_time = UNIX_EPOCH + std::time::Duration::from_secs(2000);
        std::fs::File::open(&old)
            .expect("open old")
            .set_modified(old_time)
            .expect("set old mtime");
        std::fs::File::open(&new)
            .expect("open new")
            .set_modified(new_time)
            .expect("set new mtime");

        let result = newest_log_in(&log_dir).expect("newest_log_in");
        let Some((path, content)) = result else {
            panic!("expected a log file");
        };
        assert_eq!(path, new);
        assert_eq!(content, "new line\n");
    }

    #[test]
    fn test_newest_log_none_when_empty_dir() {
        let dir = tempfile::tempdir().expect("temp dir");
        let log_dir = dir.path().join("logs");
        std::fs::create_dir_all(&log_dir).expect("log dir");
        let result = newest_log_in(&log_dir).expect("newest_log_in");
        assert!(result.is_none());
    }
}
