// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The command that shows what the server logged, live.

use std::{
    fs::read_dir,
    io::{BufWriter, Write, stdout},
    path::PathBuf
};

use tokio::{
    fs::File,
    io::{AsyncBufReadExt, AsyncReadExt, AsyncSeekExt, BufReader, SeekFrom}
};

use crate::{
    cli::{
        handlers::pretty_log::{Entry, Level, entries, format_line, is_served_request},
        output::{MARKER_OK, hint, scheme, warn}
    },
    error::{AppError, AppResult},
    podman::podman_command,
    registry::MAIN_CONTAINER,
    server::{container_running, log_dir}
};

/// The number of history lines the live view opens with.
const LIVE_TAIL_LINES: &str = "200";

/// Show the log of the server: live when the server runs, the last file
/// when it does not.
///
/// The running server is followed through its log stream: every line the
/// engine writes appears as it is written, with no file in the path and no
/// polling. With the server down the newest written log file is shown.
/// Press Ctrl-C to stop following — the server keeps running.
///
/// # Arguments
///
/// * `pretty` — filter and color the lines instead of the raw stream.
///
/// # Errors
///
/// Returns an error when the log stream or the newest log file cannot be read.
pub async fn show(pretty: bool) -> AppResult<()> {
    let colors = scheme();
    if container_running(MAIN_CONTAINER) {
        return follow_live(pretty, colors).await;
    }
    let Some(path) = newest_log_path(&log_dir())? else {
        let mut out = stdout().lock();
        let _ = out.write_all("Log — nothing has been written yet\n".as_bytes());
        let _ = writeln!(out, "The logs live in: {}", log_dir().display());
        return Ok(());
    };
    print_current(&path, pretty).await?;
    hint("The server is not running — the log above is the last one written.");
    Ok(())
}

/// Follow the running server live: the container log stream delivers every
/// line as the engine writes it — no file, no polling.
///
/// # Arguments
///
/// * `pretty` — filter and color the lines instead of printing them raw.
/// * `colors` — the palette the pretty lines are colored with.
///
/// # Errors
///
/// Returns an error when the log stream cannot be started.
async fn follow_live(pretty: bool, colors: &crate::cli::output::ColorScheme) -> AppResult<()> {
    println!("Log — following {MAIN_CONTAINER} live. Ctrl-C stops; the server keeps running.");
    tracing::info!(
        target: crate::cli::output::JOURNAL_TARGET,
        kind = crate::cli::output::KIND_INFO,
        container = MAIN_CONTAINER,
        "the log follows the container live"
    );
    let mut child = podman_command()
        .args([
            "logs",
            "--tail",
            LIVE_TAIL_LINES,
            "--follow",
            MAIN_CONTAINER
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(AppError::from)?;
    let Some(stream) = child.stdout.take() else {
        return Ok(());
    };
    let stderr = child.stderr.take();
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let mut stopped_by_user = false;
    loop {
        line.clear();
        let read = tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                stopped_by_user = true;
                break;
            }
            read = reader.read_line(&mut line) => read
        };
        match read {
            Ok(0) | Err(_) => break,
            Ok(_) => print_live_line(line.trim_end_matches('\n'), pretty, colors)
        }
    }
    let _ = child.start_kill();
    let status = child.wait().await;
    if !stopped_by_user
        && status.is_ok_and(|status| !status.success())
        && let Some(mut stderr) = stderr
    {
        let mut reason = String::new();
        let _ = stderr.read_to_string(&mut reason).await;
        warn(&format!(
            "The live log ended early — {}. Run `xenon start` to bring the server up.",
            reason.trim()
        ));
    }
    {
        let mut out = stdout().lock();
        let _ = out.write_all("Log — stopped following.\n".as_bytes());
    }
    Ok(())
}

/// Print one line of the live stream: the raw view shows what the engine
/// wrote, the pretty view keeps the signal and drops the noise.
fn print_live_line(line: &str, pretty: bool, colors: &crate::cli::output::ColorScheme) {
    if !pretty {
        println!("{line}");
        return;
    }
    if let Some(entry) = format_line(line) {
        println!("{}", styled_entry(colors, &entry));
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
    let entries = read_dir(directory)?;
    let mut files: Vec<_> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|ft| ft.is_file()))
        .collect();
    files.sort_by_key(|entry| entry.metadata().and_then(|meta| meta.modified()).ok());
    Ok(files.last().map(std::fs::DirEntry::path))
}

/// The number of lines the plain view prints: the tail of the log.
const TAIL_LINES: usize = 40;

/// The most the pretty view reads of the whole log: a multi-gigabyte log
/// is streamed, never loaded into memory whole.
const PRETTY_READ_BYTES: u64 = 32 * 1024 * 1024;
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
    {
        let mut out = stdout().lock();
        let _ = writeln!(out, "Log — {}", path.display());
        let _ = out.write_all(b"\n");
    }
    if pretty {
        let mut file = File::open(path).await?;
        let len = file.metadata().await?.len();
        let window = PRETTY_READ_BYTES.min(len);
        file.seek(SeekFrom::Start(len - window)).await?;
        let mut buf = Vec::new();
        file.read_to_end(&mut buf).await?;
        let mut text = String::from_utf8_lossy(&buf).into_owned();
        if window < len
            && let Some(end) = text.find('\n')
        {
            text.drain(..=end);
        }
        print_pretty_all(&text);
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
    let mut buf = Vec::new();
    let lines = loop {
        file.seek(SeekFrom::Start(len - window)).await?;
        buf.clear();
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
    let mut out = BufWriter::new(stdout().lock());
    for line in lines.iter().skip(start) {
        let _ = writeln!(out, "{line}");
    }
    let _ = out.flush();
    Ok(())
}

/// Print all lines in pretty style, followed by a summary.
fn print_pretty_all(content: &str) {
    let colors = scheme();
    let (requests, errors) = count_lines(content);
    let mut out = BufWriter::new(stdout().lock());
    for entry in entries(content) {
        let _ = writeln!(out, "{}", styled_entry(colors, &entry));
    }
    let _ = out.write_all(b"\n");
    let summary = format!("requests served: {requests} · errors: {errors}");
    let _ = writeln!(out, "{}", colors.colorize("dim", &summary));
    let _ = out.flush();
}

/// The served requests and the error lines of the raw log.
///
/// The served requests are counted before the pretty filter drops the
/// successful access logs, so the summary reports the traffic the log holds.
fn count_lines(content: &str) -> (u64, u64) {
    let mut requests = 0u64;
    let mut errors = 0u64;
    for line in content.lines() {
        if is_served_request(line) {
            requests += 1;
        }
        if format_line(line).is_some_and(|entry| entry.level == Level::Error) {
            errors += 1;
        }
    }
    (requests, errors)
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
    use std::{
        fs::{create_dir_all, write},
        time::UNIX_EPOCH
    };

    use super::*;

    #[test]
    fn test_format_drops_successful_access_logs() {
        let line = "2026-12-16T12:53:51.997854218+07:00 stdout F INFO:     169.254.2.1:59640 - \"GET /v1/models HTTP/1.1\" 200 OK";
        assert!(format_line(line).is_none());
    }

    #[test]
    fn test_format_line_errors_are_red() {
        let colors = crate::cli::output::ColorScheme::plain();
        let line = "2026-12-16T12:53:51.000000000+07:00 stderr F ERROR: something failed";
        let entry = format_line(line).expect("styled");
        assert_eq!(entry.level, crate::cli::handlers::pretty_log::Level::Error);
        assert!(entry.text.contains("ERROR"));
        let _ = colors;
    }

    #[test]
    fn test_format_line_warnings_are_yellow() {
        let line = "2026-12-16T12:53:51.000000000+07:00 stdout F WARNING: low memory";
        let entry = format_line(line).expect("styled");
        assert_eq!(
            entry.level,
            crate::cli::handlers::pretty_log::Level::Warning
        );
        assert!(entry.text.contains("WARNING"));
    }

    #[test]
    fn test_format_line_access_line_errors() {
        let line = "2026-12-16T12:54:55.584472777+07:00 stdout F INFO:     169.254.2.1:45830 - \"POST /v1/messages?beta=true HTTP/1.1\" 404 Not Found";
        let entry = format_line(line).expect("styled");
        assert_eq!(entry.level, crate::cli::handlers::pretty_log::Level::Error);
        assert!(entry.text.contains("404"));
    }

    #[test]
    fn test_format_line_success_startup() {
        let line =
            "2026-12-16T12:53:51.206926285+07:00 stderr F INFO:     Application startup complete.";
        let entry = format_line(line).expect("styled");
        assert_eq!(
            entry.level,
            crate::cli::handlers::pretty_log::Level::Success
        );
        assert!(entry.text.contains("startup complete"));
    }

    #[test]
    fn test_format_line_drops_noise() {
        let line = "2026-12-16T12:53:46.155294346+07:00 stderr F halogen: oom_score_adj 200 -> 500: if the host runs out of memory";
        assert!(format_line(line).is_none());
    }

    #[test]
    fn test_newest_log_picks_newest_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let log_dir = dir.path().join("logs");
        create_dir_all(&log_dir).expect("log dir");
        let old = log_dir.join("run-2026-01-01-00-00-00.log");
        let new = log_dir.join("run-2026-01-02-00-00-00.log");
        write(&old, "old line\n").expect("write old");
        write(&new, "new line\n").expect("write new");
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
        create_dir_all(&log_dir).expect("log dir");
        let result = newest_log_path(&log_dir).expect("newest_log_path");
        assert!(result.is_none());
    }
}
