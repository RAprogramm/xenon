// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Desktop notifications for the messages that matter.
//!
//! The notices go out over D-Bus through `notify-rust` and silently do
//! nothing where no desktop session carries them, so headless hosts and CI
//! are unaffected. The settings key `HALOGEN_NOTIFY` silences the notices.
//! An error notice goes out at most once per window for the same text, so a
//! background loop that keeps hitting one failure cannot flood the desktop.

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH}
};

use crate::config::{Config, source_path};

/// The app name the notices carry.
const APP_NAME: &str = "halogen";

/// How long one identical error notice stays silent for.
const ERROR_NOTICE_WINDOW_SECS: u64 = 10 * 60;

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
    let _ = notify_rust::Notification::new()
        .summary(title)
        .body(message)
        .appname(APP_NAME)
        .show();
}

/// Tell the desktop about a failure, unless it just told the same one.
///
/// The caller decides whether the desktop is the right channel at all; this
/// keeps a repeating failure from repeating the popup.
pub fn notify_error(error: &dyn std::fmt::Display) {
    let message = format!("Error: {error}");
    if !notice_due(&message) {
        return;
    }
    notify("Xenon", &message);
    record_notice(&message);
}

/// Whether the same message was not sent inside the window.
fn notice_due(message: &str) -> bool {
    notice_due_at(
        crate::config::state::notified_error().as_deref(),
        message,
        now_secs()
    )
}

/// Whether the notice may go out at `now`, judged from the last record.
///
/// A record the clock cannot parse, a hash that names another message, and
/// a missing record all let the notice through.
fn notice_due_at(record: Option<&str>, message: &str, now: u64) -> bool {
    let Some((hash, at)) = record.and_then(|entry| entry.rsplit_once('-')) else {
        return true;
    };
    if hash != message_hash(message) {
        return true;
    }
    let at: u64 = at.parse().unwrap_or(0);
    now.saturating_sub(at) >= ERROR_NOTICE_WINDOW_SECS
}

/// Remember the notice the desktop was just sent.
fn record_notice(message: &str) {
    let record = format!("{}-{}", message_hash(message), now_secs());
    let _ = crate::config::state::set_notified_error(&record);
}

/// The hash that identifies one notice text.
fn message_hash(message: &str) -> String {
    let mut hasher = DefaultHasher::new();
    message.hash(&mut hasher);
    format!("{:x}", hasher.finish())
}

/// Seconds since the Unix epoch.
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_notice_goes_out() {
        assert!(notice_due_at(None, "Error: one", 1_000));
    }

    #[test]
    fn the_same_notice_stays_silent_inside_the_window() {
        let message = "Error: one";
        let record = format!("{}-1000", message_hash(message));
        assert!(!notice_due_at(Some(&record), message, 1_000 + 599));
    }

    #[test]
    fn the_same_notice_goes_out_again_after_the_window() {
        let message = "Error: one";
        let record = format!("{}-1000", message_hash(message));
        assert!(notice_due_at(Some(&record), message, 1_000 + 600));
    }

    #[test]
    fn another_message_notifies_right_away() {
        let message = "Error: one";
        let record = format!("{}-1000", message_hash(message));
        assert!(notice_due_at(Some(&record), "Error: two", 1_001));
    }

    #[test]
    fn a_record_the_clock_cannot_parse_notifies() {
        let message = "Error: one";
        let record = format!("{}-later", message_hash(message));
        assert!(notice_due_at(Some(&record), message, 1_001));
    }
}
