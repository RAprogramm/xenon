// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The command that shows what the server logged.

use crate::{
    cli::output::{hint, scheme},
    error::AppResult
};

/// Show the tail of the newest log file.
///
/// Plain prints the last lines as the engine wrote them. Pretty filters the
/// noise: startup, errors, warnings, and the requests grouped, colored by
/// meaning.
///
/// # Arguments
///
/// * `pretty` — filter and color the lines instead of the raw tail.
///
/// # Errors
///
/// Returns an error when the log folder or the newest log file cannot be read.
pub fn show(pretty: bool) -> AppResult<()> {
    let Some((path, content)) = newest_log()? else {
        println!("Log — nothing has been written yet");
        println!("The logs live in: {}", crate::server::log_dir().display());
        return Ok(());
    };

    println!("Log — {}", path.display());
    println!();

    let lines: Vec<&str> = content.lines().collect();
    if pretty {
        print_pretty(&lines);
    } else {
        let start = lines.len().saturating_sub(40);
        for line in &lines[start..] {
            println!("{line}");
        }
    }

    hint("Next: watch live — `tail -f` on the path above, restart — `hfs model restart`");
    Ok(())
}

/// The content of the newest log file.
///
/// # Errors
///
/// Returns an error when the folder cannot be read.
fn newest_log() -> AppResult<Option<(std::path::PathBuf, String)>> {
    let directory = crate::server::log_dir();
    if !directory.exists() {
        return Ok(None);
    }

    let entries = std::fs::read_dir(&directory)?;
    let mut files: Vec<_> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|ft| ft.is_file()))
        .collect();
    files.sort_by_key(|entry| entry.metadata().and_then(|meta| meta.modified()).ok());

    let Some(last) = files.last() else {
        return Ok(None);
    };

    Ok(Some((last.path(), std::fs::read_to_string(last.path())?)))
}

/// Print the meaningful lines, colored, with the request noise grouped.
fn print_pretty(lines: &[&str]) {
    let colors = scheme();
    let mut requests = 0u64;
    let mut errors = 0u64;

    for line in lines {
        let trimmed = line.trim_start();

        if is_access_line(trimmed) {
            requests += 1;
            continue;
        }

        if trimmed.contains("ERROR") || trimmed.contains("Traceback") {
            errors += 1;
            println!("{}", colors.colorize("red", line));
        } else if trimmed.contains("WARNING") {
            println!("{}", colors.colorize("yellow", line));
        } else if trimmed.contains("Application startup complete")
            || trimmed.contains("Uvicorn running")
        {
            println!("{}", colors.colorize("green", &format!("✓ {trimmed}")));
        } else if trimmed.contains("version 0.")
            || trimmed.contains("listening on")
            || trimmed.contains("stop requested")
            || trimmed.contains("shutting down")
            || trimmed.contains("GTT in use")
            || trimmed.contains("warm start")
        {
            println!("{}", colors.colorize("bold", line));
        } else if trimmed.starts_with("flash_serve:") || trimmed.starts_with("serve_api:") {
            println!("{}", colors.colorize("dim", line));
        } else if !trimmed.starts_with("INFO:") {
            println!("{line}");
        }
    }

    println!();
    let summary = format!("requests served: {requests} · errors: {errors}");
    println!("{}", colors.colorize("dim", &summary));
}

/// Whether a line is a uvicorn access log entry.
fn is_access_line(trimmed: &str) -> bool {
    trimmed.starts_with("INFO:") && (trimmed.contains("HTTP/1.1") || trimmed.contains("HTTP/1.0"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_access_line_recognized() {
        assert!(is_access_line(
            "INFO:     192.168.2.19:50760 - \"GET /v1/models HTTP/1.1\" 200 OK"
        ));
        assert!(!is_access_line("flash_serve: grammar loaded"));
    }
}
