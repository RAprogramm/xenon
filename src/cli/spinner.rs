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
        Self::build(label, ProgressStyle::default_spinner(), 0)
    }

    /// Start a spinner that splits the wait into `steps` and draws a bar
    /// that stretches the full line: the position over the total, filled as
    /// the steps land.
    #[must_use]
    pub fn stepped(label: &str, steps: u64) -> Self {
        ProgressStyle::default_bar()
            .template("{spinner} {msg} {wide_bar:.cyan/dim} {pos}/{len}")
            .map_or_else(
                |_| Self::start(label),
                |style| Self::build(label, style, steps)
            )
    }

    /// Start a spinner for a call of unknown length: the line keeps the
    /// label and the time the call has taken, and no bar stretches.
    #[must_use]
    pub fn unbounded(label: &str) -> Self {
        ProgressStyle::default_spinner()
            .template("{spinner} {msg} {elapsed}")
            .map_or_else(|_| Self::start(label), |style| Self::build(label, style, 0))
    }

    fn build(label: &str, style: ProgressStyle, steps: u64) -> Self {
        let done = Arc::new(AtomicBool::new(false));
        let bar = ProgressBar::new(steps);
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

    /// Mark one step of the collection done; the bar moves one forward.
    pub fn advance(&self) {
        self.bar.inc(1);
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
    fn a_stepped_bar_walks_its_steps_without_waiting() {
        let started = Instant::now();
        {
            let spinner = Spinner::stepped("Checking", 3);
            spinner.advance();
            spinner.stage("Checking one...");
            spinner.advance();
            spinner.stage("Checking two...");
            spinner.advance();
        }
        assert!(started.elapsed() < SHOW_AFTER);
    }
}
