// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The command that shows what the server logged, live.

use std::{path::PathBuf, time::Duration};

use tokio::{
    fs::File,
    io::{self, AsyncReadExt, AsyncSeekExt, SeekFrom}
};

use crate::{
    cli::{
        handlers::pretty_log::{Entry, Level, format_line},
        output::{MARKER_OK, hint, scheme}
    },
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
    let Some(path) = newest_log_path(&crate::server::log_dir())? else {
        println!("Log — nothing has been written yet");
        println!("The logs live in: {}", crate::server::log_dir().display());
        return Ok(());
    };

    print_current(&path, pretty).await?;
    hint("Press Ctrl-C to stop following the log. The server keeps running.");

    follow(path, pretty, colors).await?;

    println!("Log — stopped following.");
    Ok(())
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

/// The number of lines the plain view prints: the tail of the log.
const TAIL_LINES: usize = 40;
/// The first window of bytes the plain tail reads from the end of the file.
/// It grows while the log holds fewer than [`TAIL_LINES`] lines in the
/// window, so a file of very long lines still prints its whole tail.
const TAIL_WINDOW_BYTES: u64 = 64 * 1024;

/// Print the newest log file: the header, then the lines the view shows.
///
/// The pretty view reads the whole file — the filter keeps the signal of
/// the whole log — while the plain view reads only a bounded window at the
/// end of the file and prints its last [`TAIL_LINES`] lines.
///
/// # Errors
///
/// Returns an error when the file cannot be read.
async fn print_current(path: &std::path::Path, pretty: bool) -> AppResult<()> {
    println!("Log — {}", path.display());
    println!();

    if pretty {
        let content = tokio::fs::read_to_string(path).await?;
        print_pretty_all(&content);
    } else {
        print_plain_tail(path).await?;
    }
    Ok(())
}

/// Print the last [`TAIL_LINES`] lines of the log file, read through a
/// bounded window at its end, so a huge log costs no more than the lines it
/// prints.
///
/// # Errors
///
/// Returns an error when the file cannot be read.
async fn print_plain_tail(path: &std::path::Path) -> AppResult<()> {
    let mut file = File::open(path).await?;
    let len = file.metadata().await?.len();

    let mut window = TAIL_WINDOW_BYTES.min(len);
    let lines = loop {
        file.seek(SeekFrom::Start(len - window)).await?;
        let mut buf = Vec::new();
        file.read_to_end(&mut buf).await?;

        let text = String::from_utf8_lossy(&buf);
        let text = if window < len {
            text.split_once('\n').map_or("", |(_, rest)| rest)
        } else {
            &*text
        };
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        if lines.len() >= TAIL_LINES || window == len {
            break lines;
        }
        window = (window * 2).min(len);
    };

    let start = lines.len().saturating_sub(TAIL_LINES);
    for line in lines.iter().skip(start) {
        println!("{line}");
    }
    Ok(())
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

        let len = match tokio::fs::metadata(&path).await {
            Ok(meta) => meta.len(),
            Err(_) => continue
        };
        if len < position {
            file.seek(SeekFrom::Start(0))
                .await
                .map_err(|source| AppError::IoError {
                    code:    source.raw_os_error().unwrap_or(-1),
                    message: source.to_string()
                })?;
            position = 0;
        }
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

        position = file
            .stream_position()
            .await
            .map_err(|source| AppError::IoError {
                code:    source.raw_os_error().unwrap_or(-1),
                message: source.to_string()
            })?;

        let text = String::from_utf8_lossy(&buf);
        let combined = format!("{partial}{text}");
        partial.clear();

        for line in combined.split_inclusive('\n') {
            if line.ends_with('\n') {
                if first_new {
                    first_new = false;
                    println!("{}", colors.colorize("dim", "--- new lines ---"));
                }
                print_line(line.trim_end_matches('\n'), pretty);
            } else {
                partial.push_str(line);
            }
        }
    }

    if !partial.is_empty() {
        print_line(&partial, pretty);
    }

    Ok(())
}

/// Print one log line, applying the pretty filter when requested.
fn print_line(line: &str, pretty: bool) {
    if pretty {
        print_pretty_line(line);
    } else {
        println!("{line}");
    }
}

/// Print all lines in pretty style, followed by a summary.
fn print_pretty_all(content: &str) {
    let colors = scheme();
    let (requests, errors) = count_lines(content);

    for entry in crate::cli::handlers::pretty_log::entries(content) {
        println!("{}", styled_entry(colors, &entry));
    }

    println!();
    let summary = format!("requests served: {requests} · errors: {errors}");
    println!("{}", colors.colorize("dim", &summary));
}

/// The served requests and the error lines of the raw log.
///
/// The served requests are counted before the pretty filter drops the
/// successful access logs, so the summary reports the traffic the log holds.
fn count_lines(content: &str) -> (u64, u64) {
    let mut requests = 0u64;
    let mut errors = 0u64;

    for line in content.lines() {
        if crate::cli::handlers::pretty_log::is_served_request(line) {
            requests += 1;
        }
        if format_line(line).is_some_and(|entry| entry.level == Level::Error) {
            errors += 1;
        }
    }

    (requests, errors)
}

/// Print one line in pretty style, without the end summary.
fn print_pretty_line(line: &str) {
    let colors = scheme();

    if let Some(entry) = format_line(line) {
        println!("{}", styled_entry(colors, &entry));
    } else {
        println!("{line}");
    }
}

/// One pretty entry in the colors of the terminal: the success marker goes
/// before the text so the line reads as a positive event.
fn styled_entry(colors: &crate::cli::output::ColorScheme, entry: &Entry) -> String {
    let text = &entry.text;
    match entry.level {
        Level::Error => colors.colorize("red", text),
        Level::Warning => colors.colorize("yellow", text),
        Level::Success => colors.colorize("green", &format!("{MARKER_OK} {text}")),
        Level::Info => colors.colorize("cyan", text),
        Level::Muted => colors.colorize("dim", text)
    }
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use super::*;

    #[test]
    fn test_format_drops_successful_access_logs() {
        let line = "2026-12-16T12:53:51.997854218+07:00 stdout F INFO:     169.254.2.1:59640 - \"GET /v1/models HTTP/1.1\" 200 OK";
        assert!(crate::cli::handlers::pretty_log::format_line(line).is_none());
    }

    #[test]
    fn test_format_line_errors_are_red() {
        let colors = crate::cli::output::ColorScheme::plain();
        let line = "2026-12-16T12:53:51.000000000+07:00 stderr F ERROR: something failed";
        let entry = crate::cli::handlers::pretty_log::format_line(line).expect("styled");
        assert_eq!(entry.level, crate::cli::handlers::pretty_log::Level::Error);
        assert!(entry.text.contains("ERROR"));
        let _ = colors;
    }

    #[test]
    fn test_format_line_warnings_are_yellow() {
        let line = "2026-12-16T12:53:51.000000000+07:00 stdout F WARNING: low memory";
        let entry = crate::cli::handlers::pretty_log::format_line(line).expect("styled");
        assert_eq!(
            entry.level,
            crate::cli::handlers::pretty_log::Level::Warning
        );
        assert!(entry.text.contains("WARNING"));
    }

    #[test]
    fn test_format_line_access_line_errors() {
        let line = "2026-12-16T12:54:55.584472777+07:00 stdout F INFO:     169.254.2.1:45830 - \"POST /v1/messages?beta=true HTTP/1.1\" 404 Not Found";
        let entry = crate::cli::handlers::pretty_log::format_line(line).expect("styled");
        assert_eq!(entry.level, crate::cli::handlers::pretty_log::Level::Error);
        assert!(entry.text.contains("404"));
    }

    #[test]
    fn test_format_line_success_startup() {
        let line =
            "2026-12-16T12:53:51.206926285+07:00 stderr F INFO:     Application startup complete.";
        let entry = crate::cli::handlers::pretty_log::format_line(line).expect("styled");
        assert_eq!(
            entry.level,
            crate::cli::handlers::pretty_log::Level::Success
        );
        assert!(entry.text.contains("startup complete"));
    }

    #[test]
    fn test_format_line_drops_noise() {
        let line = "2026-12-16T12:53:46.155294346+07:00 stderr F halogen: oom_score_adj 200 -> 500: if the host runs out of memory";
        assert!(crate::cli::handlers::pretty_log::format_line(line).is_none());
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

        let result = newest_log_path(&log_dir).expect("newest_log_path");
        let Some(path) = result else {
            panic!("expected a log file");
        };
        assert_eq!(path, new);
        assert_eq!(
            std::fs::read_to_string(&path).expect("read the log"),
            "new line\n"
        );
    }

    #[test]
    fn test_summary_counts_served_requests_before_the_filter() {
        let access = |status: &str| {
            format!(
                "2026-12-16T12:53:51.997854218+07:00 stdout F INFO:     169.254.2.1:59640 - \"GET /v1/models HTTP/1.1\" {status}"
            )
        };
        let content = [
            access("200 OK"),
            access("200 OK"),
            access("200 OK"),
            access("404 Not Found")
        ]
        .join("\n");

        assert_eq!(count_lines(&content), (3, 1));
    }

    #[test]
    fn test_newest_log_none_when_empty_dir() {
        let dir = tempfile::tempdir().expect("temp dir");
        let log_dir = dir.path().join("logs");
        std::fs::create_dir_all(&log_dir).expect("log dir");
        let result = newest_log_path(&log_dir).expect("newest_log_path");
        assert!(result.is_none());
    }
}
