// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The status document the widget writes: the flat `KEY=value` file, the
//! rates it carries, and the ages read back from it.

use std::{
    fs::metadata,
    time::{SystemTime, UNIX_EPOCH}
};

mod document;
mod rates;
mod refresh;

pub use refresh::{OPEN_SECS_DEFAULT, widget_secs, write_files};

/// The seconds since a file was last touched, large when it is missing.
pub fn file_age_secs(path: &std::path::Path) -> u64 {
    let Ok(meta) = metadata(path) else {
        return u64::MAX;
    };
    let modified = meta
        .modified()
        .ok()
        .and_then(|moment| moment.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_secs());
    now_ms().saturating_sub(modified.saturating_mul(1000)) / 1000
}

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or_default()
        })
}
