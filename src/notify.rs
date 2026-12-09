// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Desktop notifications for long-running operations.
//!
//! Uses `notify-send` when available and silently does nothing otherwise, so
//! headless hosts and CI are unaffected.

use std::process::Command;

/// Send a desktop notification with a title and body.
///
/// Falls back to a plain line on stderr when `notify-send` is not installed,
/// so the message is never lost.
pub fn notify(title: &str, message: &str) {
    let args = ["--app-name=halogen", title, message];
    let status = Command::new("notify-send").args(args).status();
    match status {
        Ok(status) if status.success() => {}
        _ => {
            eprintln!("{title}: {message}");
        }
    }
}

/// Send a success or failure notification for a long-running operation.
///
/// # Arguments
///
/// * `title` — the name of the operation.
/// * `succeeded` — whether the operation finished well.
/// * `message` — what happened.
pub fn notify_result(title: &str, succeeded: bool, message: &str) {
    let prefix = if succeeded { "Done" } else { "Failed" };
    notify(title, &format!("{prefix}: {message}"));
}
