// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The spinner that appears only when a collection waits long enough.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering}
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant}
};

use indicatif::{ProgressBar, ProgressDrawTarget, ProgressStyle};

/// The wait a spinner earns: a collection shorter than this shows nothing.
pub const SHOW_AFTER: Duration = Duration::from_millis(300);
/// The pace at which the guard watches for the collection ending.
const POLL: Duration = Duration::from_millis(20);

/// A spinner for a data-gathering wait.
///
/// The collection runs while the guard watches from its own thread: the
/// first frame turns only once the wait passes [`SHOW_AFTER`], so a fast
/// collection never flashes. The frames go to stderr and the bar stays
/// hidden away from a terminal, so a pipe carries no frames. Dropping the
/// guard wakes the thread, clears the line, and ends it.
///
/// A long collection names its stage as it moves: [`Spinner::stage`] turns
/// the label to what runs now, and the bar shows the new label from its
/// first frame on. The guard is `Sync`, so a collection may name its
/// stages from inside an async task.
pub struct Spinner {
    done:   Arc<AtomicBool>,
    worker: Mutex<Option<JoinHandle<()>>>,
    bar:    ProgressBar
}

impl Spinner {
    /// Start the spinner for a collection with the given label.
    #[must_use]
    pub fn start(label: &str) -> Self {
        Self::build(label, ProgressStyle::default_spinner())
    }

    /// Start a spinner for a call of unknown length: the line keeps the
    /// label and the time the call has taken, and no bar stretches.
    #[must_use]
    pub fn unbounded(label: &str) -> Self {
        ProgressStyle::default_spinner()
            .template("{spinner} {msg} {elapsed}")
            .map_or_else(|_| Self::start(label), |style| Self::build(label, style))
    }

    fn build(label: &str, style: ProgressStyle) -> Self {
        let done = Arc::new(AtomicBool::new(false));
        let bar = ProgressBar::new(0);
        bar.set_draw_target(ProgressDrawTarget::hidden());
        bar.set_style(style);
        bar.set_message(label.to_string());
        let worker = thread::spawn({
            let done = Arc::clone(&done);
            let bar = bar.clone();
            move || {
                let opened = Instant::now();
                while opened.elapsed() < SHOW_AFTER && !done.load(Ordering::Relaxed) {
                    thread::sleep(POLL);
                }
                if done.load(Ordering::Relaxed) {
                    return;
                }
                bar.set_draw_target(ProgressDrawTarget::stderr());
                bar.enable_steady_tick(POLL);
                while !done.load(Ordering::Relaxed) {
                    thread::sleep(POLL);
                }
                bar.finish_and_clear();
            }
        });
        Self {
            done,
            worker: Mutex::new(Some(worker)),
            bar
        }
    }

    /// Name the stage the collection runs now; the line turns to it.
    pub fn stage(&self, message: &str) {
        self.bar.set_message(message.to_string());
    }

    /// Mark one step of the collection done.
    pub fn advance(&self) {
        self.bar.inc(1);
    }

    /// Print a permanent line while the collection runs: the bar clears its
    /// line, the closure writes the line on the report stream, and the bar
    /// redraws with the stage it carries. A frame never overwrites the line,
    /// so the line stays in the terminal scrollback to copy.
    ///
    /// # Arguments
    ///
    /// * `message` — the permanent line to print.
    /// * `print` — writes the line on the report stream, stdout or stderr.
    pub fn say(&self, message: &str, print: impl FnOnce(&str)) {
        self.bar.suspend(|| print(message));
    }
}

impl Drop for Spinner {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Relaxed);
        let worker = self.worker.get_mut().map_or(None, Option::take);
        if let Some(worker) = worker {
            let _ = worker.join();
        }
    }
}

/// The stage line naming the check that runs: the first model of the checks
/// still running and how many more run beside it.
#[must_use]
pub fn checking_stage(what: &str, first: &str, more: usize) -> String {
    match more {
        0 => format!("Checking {what} for {first}..."),
        more => format!("Checking {what} for {first} and {more} more...")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_collection_drops_without_waiting() {
        let started = Instant::now();
        {
            let _spinner = Spinner::start("Collecting");
        }
        assert!(started.elapsed() < SHOW_AFTER);
    }

    #[test]
    fn a_stage_rename_before_the_delay_draws_nothing() {
        let spinner = Spinner::start("Reading the manifest...");
        spinner.stage("Checking the files...");
        drop(spinner);
    }

    #[test]
    fn an_unbounded_spinner_clears_on_drop() {
        let started = Instant::now();
        {
            let spinner = Spinner::unbounded("Pulling the image");
            spinner.stage("Pulling the layers...");
        }
        assert!(started.elapsed() < SHOW_AFTER);
    }

    #[test]
    fn a_single_check_names_it_alone() {
        assert_eq!(
            checking_stage("the model files", "decider-0.8b", 0),
            "Checking the model files for decider-0.8b..."
        );
    }

    #[test]
    fn one_more_check_names_the_pair() {
        assert_eq!(
            checking_stage("the model files", "decider-0.8b", 1),
            "Checking the model files for decider-0.8b and 1 more..."
        );
    }

    #[test]
    fn three_more_checks_carry_the_count() {
        assert_eq!(
            checking_stage("the NPU model files", "decider-0.8b", 3),
            "Checking the NPU model files for decider-0.8b and 3 more..."
        );
    }

    #[test]
    fn a_said_line_reaches_the_report_stream() {
        let spinner = Spinner::start("Collecting");
        let mut seen = Vec::new();
        spinner.say("a permanent line", |line| seen.push(line.to_string()));
        assert_eq!(seen, ["a permanent line"]);
    }
}
