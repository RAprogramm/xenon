// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Download progress — a bar on a terminal, sparse lines in a pipe.

use std::{
    io::{IsTerminal, Write, stderr},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU64, Ordering}
    }
};

use indicatif::{ProgressBar, ProgressDrawTarget, ProgressStyle};

use crate::{cli::output::init_colors, weights::downloader::ProgressCallback};

/// Whether a progress update crosses a ten-percent boundary in a pipe.
#[must_use]
const fn should_print_pipe(percent: u64, previous: u64) -> bool {
    percent >= 100 || percent >= previous.saturating_add(10)
}

/// The message the terminal line carries: the label, the percent, and the
/// gibibyte numbers, with the completion marker once the download ends.
#[must_use]
fn line(label: &str, percent: u64, done: f64, total: f64, finished: bool) -> String {
    let numbers = format!("{label} {percent:>3}% {done:>5.1}/{total:.1} GiB");
    if finished {
        format!("{numbers} ●")
    } else {
        numbers
    }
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
    let bar: OnceLock<ProgressBar> = OnceLock::new();
    let last_percent = Arc::new(AtomicU64::new(u64::MAX));
    let label = label.to_string();
    Arc::new(move |current, total| {
        if total == 0 {
            return;
        }
        let percent = current.saturating_mul(100) / total;
        let done = crate::weights::gibibytes_f64(current);
        let total_gib = crate::weights::gibibytes_f64(total);
        if tty {
            let bar = bar.get_or_init(|| {
                let bar = ProgressBar::new(total);
                bar.set_draw_target(ProgressDrawTarget::stderr());
                bar.set_style(
                    ProgressStyle::default_bar()
                        .template("{spinner} {msg} {wide_bar:.green/dim}")
                        .unwrap_or_else(|_| ProgressStyle::default_bar())
                );
                bar
            });
            let finished = percent >= 100;
            bar.set_message(line(&label, percent, done, total_gib, finished));
            bar.set_position(current);
            if finished {
                bar.finish();
            }
            return;
        }
        let previous = last_percent.swap(percent, Ordering::Relaxed);
        if !should_print_pipe(percent, previous) {
            return;
        }
        let colors = init_colors();
        let plain = format!("{label}: {percent}% ({done:.1}/{total_gib:.1} GiB)");
        if percent >= 100 {
            let _ = writeln!(stderr(), "{} ●", colors.colorize("green", &plain));
        } else {
            let _ = writeln!(stderr(), "{plain}");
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
    fn test_line_carries_the_percent_and_the_gibibytes() {
        assert_eq!(
            line("model.safetensors", 34, 35.0, 103.0, false),
            "model.safetensors  34%  35.0/103.0 GiB"
        );
        assert_eq!(
            line("model.safetensors", 100, 103.0, 103.0, true),
            "model.safetensors 100% 103.0/103.0 GiB ●"
        );
    }

    #[test]
    fn test_reporter_reaches_completion() {
        let callback = reporter("test");
        callback(0, 100);
        callback(50, 100);
        callback(100, 100);
    }
}
