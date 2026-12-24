// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The cadence of the widget: how long the status stays fresh between the
//! refreshes it shows.

use super::files::file_age_secs;

/// How the refresh runs this cycle.
pub enum Cadence {
    /// The widget is open: the full document, the log tail and the rate
    /// sample. A machine whose heartbeat never appeared also lands here,
    /// gated on the closed interval so the document stays as fresh as the
    /// bar would be.
    Full,
    /// The widget is closed and the closed interval has run out: the bar
    /// value alone.
    Bar,
    /// The interval has not run out yet: this cycle writes nothing.
    Skip
}

/// The cadence of this run, from the heartbeat and the intervals.
pub fn cadence(dir: &std::path::Path, open_secs: u64, closed_secs: u64) -> Cadence {
    let heartbeat = dir.join("open");
    if !heartbeat.exists() {
        return if file_age_secs(&dir.join("status.env")) >= closed_secs {
            Cadence::Full
        } else {
            Cadence::Skip
        };
    }
    let age = file_age_secs(&heartbeat);
    let fresh_for = open_secs.saturating_mul(3).max(5);
    if age <= fresh_for {
        Cadence::Full
    } else if file_age_secs(&dir.join("bar.env")) >= closed_secs {
        Cadence::Bar
    } else {
        Cadence::Skip
    }
}
