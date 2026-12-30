// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The clock helpers the crate shares.

use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds since the Unix epoch, zero when the clock is before it.
#[must_use]
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

/// Seconds since the Unix epoch as the short UTC date, `2026-12-30`.
///
/// An epoch second or a moment before the epoch has no date to state.
///
/// # Arguments
///
/// * `secs` — the moment as seconds since the Unix epoch.
///
/// # Returns
///
/// The date as `YYYY-MM-DD`, or `None` when the second names no moment.
#[must_use]
pub fn short_date(secs: u64) -> Option<String> {
    let seconds = i64::try_from(secs).ok()?;
    if seconds <= 0 {
        return None;
    }
    jiff::Timestamp::from_second(seconds)
        .map(|moment| moment.strftime("%Y-%m-%d").to_string())
        .ok()
}
