// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The command that shows what the server logged.

use crate::error::AppResult;

/// Show the tail of the newest log file.
///
/// # Errors
///
/// Returns an error when the log folder or the newest log file cannot be read.
pub fn show() -> AppResult<()> {
    let directory = crate::server::log_dir();
    if !directory.exists() {
        println!("Log — nothing has been written yet");
        println!("The logs live in: {}", directory.display());
        return Ok(());
    }

    let entries = std::fs::read_dir(&directory)?;
    let mut files: Vec<_> = entries.filter_map(Result::ok).collect();
    files.sort_by_key(|entry| entry.metadata().and_then(|meta| meta.modified()).ok());

    let Some(last) = files.last() else {
        println!("Log — nothing has been written yet");
        println!("The logs live in: {}", directory.display());
        return Ok(());
    };

    println!("Log — {}", last.path().display());
    println!();
    let content = std::fs::read_to_string(last.path())?;
    let lines: Vec<&str> = content.lines().collect();
    let start = lines.len().saturating_sub(40);
    for line in &lines[start..] {
        println!("{line}");
    }
    crate::cli::output::hint(
        "Next: watch the model live — `hfs log`, restart — `hfs model restart`"
    );
    Ok(())
}
