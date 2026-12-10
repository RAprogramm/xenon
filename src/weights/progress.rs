// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Download progress — a bar on a terminal, sparse lines in a pipe.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering}
};

/// The bytes of one gibibyte.
const GIB: f64 = 1_073_741_824.0;

use crate::weights::downloader::ProgressCallback;

/// The width of the progress bar in characters.
const BAR_WIDTH: usize = 24;

/// Build the progress callback the downloader calls.
///
/// On a terminal the bar redraws one line on standard error; in a pipe every
/// ten percent lands as its own line, so logs stay readable. The gibibyte
/// numbers ride along.
///
/// # Arguments
///
/// * `label` — what is downloading, for example the checkpoint file.
///
/// # Returns
///
/// The callback, or `None` when the caller runs quietly.
#[must_use]
pub fn reporter(label: &str) -> Option<ProgressCallback> {
    let tty = atty::is(atty::Stream::Stderr);
    let last_percent = Arc::new(AtomicU64::new(u64::MAX));
    let label = label.to_string();

    Some(Arc::new(move |current, total| {
        if total == 0 {
            return;
        }
        let percent = current.saturating_mul(100) / total;
        let previous = last_percent.swap(percent, Ordering::Relaxed);
        if !tty && percent < previous.saturating_sub(9) && percent < 100 {
            return;
        }

        let colors = crate::cli::output::init_colors();
        let line = if tty {
            let filled =
                usize::try_from(percent).map_or(BAR_WIDTH, |percent| percent * BAR_WIDTH / 100);
            let bar = format!("{}{}", "=".repeat(filled), " ".repeat(BAR_WIDTH - filled));
            format!(
                "\r{} [{}] {:>3}% {:>5.1}/{:.1} GiB",
                label,
                colors.colorize("green", &bar),
                percent,
                f64::from(u32::try_from(current).unwrap_or(u32::MAX)) / GIB,
                f64::from(u32::try_from(total).unwrap_or(u32::MAX)) / GIB
            )
        } else {
            format!(
                "{}: {}% ({:.1}/{:.1} GiB)",
                label,
                percent,
                f64::from(u32::try_from(current).unwrap_or(u32::MAX)) / GIB,
                f64::from(u32::try_from(total).unwrap_or(u32::MAX)) / GIB
            )
        };

        if percent >= 100 {
            eprintln!("{} ✓", colors.colorize("green", &line));
        } else if tty {
            eprint!("{line}");
        } else {
            eprintln!("{line}");
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reporter_reaches_completion() {
        if let Some(callback) = reporter("test") {
            callback(0, 100);
            callback(50, 100);
            callback(100, 100);
        }
    }
}
