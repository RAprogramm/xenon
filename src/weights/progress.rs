// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Download progress — a bar on a terminal, sparse lines in a pipe.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use crate::weights::downloader::ProgressCallback;

/// The width of the progress bar in characters.
const BAR_WIDTH: usize = 24;

/// Whether a progress update crosses a ten-percent boundary in a pipe.
#[must_use]
const fn should_print_pipe(percent: u64, previous: u64) -> bool {
    percent >= 100 || percent >= previous.saturating_add(10)
}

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
        if !tty && !should_print_pipe(percent, previous) {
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
                crate::weights::gibibytes(current),
                crate::weights::gibibytes(total)
            )
        } else {
            format!(
                "{}: {}% ({:.1}/{:.1} GiB)",
                label,
                percent,
                crate::weights::gibibytes(current),
                crate::weights::gibibytes(total)
            )
        };

        if percent >= 100 {
            eprintln!("{} ●", colors.colorize("green", &line));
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
    fn test_pipe_prints_once_per_decade() {
        assert!(!should_print_pipe(0, u64::MAX));
        assert!(!should_print_pipe(9, 0));
        assert!(should_print_pipe(10, 0));
        assert!(!should_print_pipe(19, 10));
        assert!(should_print_pipe(55, 10));
        assert!(should_print_pipe(100, 99));
    }

    #[test]
    fn test_reporter_reaches_completion() {
        if let Some(callback) = reporter("test") {
            callback(0, 100);
            callback(50, 100);
            callback(100, 100);
        }
    }
}
