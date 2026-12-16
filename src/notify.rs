// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Desktop notifications for the messages that matter.
//!
//! Uses `notify-send` when the machine carries it and silently does nothing
//! otherwise, so headless hosts and CI are unaffected. The settings key
//! `HALOGEN_NOTIFY` silences the notices.

use std::{
    process::{Command, Stdio},
    sync::OnceLock,
};

use crate::config::{Config, source_path};

/// The app name the notices carry.
const APP_NAME: &str = "halogen";

/// Whether the machine sends desktop notices.
fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();

    *ENABLED.get_or_init(|| {
        let path = source_path();
        if !path.exists() {
            return true;
        }

        Config::load_ignoring_unknown_keys(&path)
            .map_or(true, |config| config.halogen_notify.unwrap_or(true))
    })
}

/// Send a desktop notification with a title and body.
///
/// A missing daemon, a headless machine, or a refused call never fails the
/// command that reports.
pub fn notify(title: &str, message: &str) {
    if !enabled() {
        return;
    }

    let _ = Command::new("notify-send")
        .args(["--app-name", APP_NAME, title, message])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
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
