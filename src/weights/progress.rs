// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Download progress — a bar on a terminal, sparse lines in a pipe.

use std::{
    io::{IsTerminal, Write, stderr},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering}
    }
};

use crate::{cli::output::init_colors, weights::downloader::ProgressCallback};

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
#[must_use]
pub fn reporter(label: &str) -> ProgressCallback {
    let tty = stderr().is_terminal();
    let last_percent = Arc::new(AtomicU64::new(u64::MAX));
    let label = label.to_string();
    Arc::new(move |current, total| {
        if total == 0 {
            return;
        }
        let percent = current.saturating_mul(100) / total;
        let previous = last_percent.swap(percent, Ordering::Relaxed);
        if !tty && !should_print_pipe(percent, previous) {
            return;
        }
        let colors = init_colors();
        let line = if tty {
            let filled =
                usize::try_from(percent).map_or(BAR_WIDTH, |percent| percent * BAR_WIDTH / 100);
            let bar = format!("{}{}", "=".repeat(filled), " ".repeat(BAR_WIDTH - filled));
            format!(
                "\r{label} [{colored}] {percent:>3}% {done:>5.1}/{total:.1} GiB",
                colored = colors.colorize("green", &bar),
                done = crate::weights::gibibytes_f64(current),
                total = crate::weights::gibibytes_f64(total)
            )
        } else {
            format!(
                "{label}: {percent}% ({done:.1}/{total:.1} GiB)",
                done = crate::weights::gibibytes_f64(current),
                total = crate::weights::gibibytes_f64(total)
            )
        };
        let mut err = stderr();
        if percent >= 100 {
            let _ = writeln!(err, "{} ●", colors.colorize("green", &line));
        } else if tty {
            let _ = write!(err, "{line}");
            let _ = err.flush();
        } else {
            let _ = writeln!(err, "{line}");
        }
    })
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
        let callback = reporter("test");
        callback(0, 100);
        callback(50, 100);
        callback(100, 100);
    }
}
