// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The spinner that appears only when a collection waits long enough.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering}
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant}
};

use indicatif::{ProgressBar, ProgressStyle};

/// The wait a spinner earns: a collection shorter than this shows nothing.
const SHOW_AFTER: Duration = Duration::from_millis(300);
/// The pace at which the guard watches for the collection ending.
const POLL: Duration = Duration::from_millis(20);

/// A spinner for a data-gathering wait.
///
/// The collection runs while the guard watches from its own thread: the
/// first frame turns only once the wait passes [`SHOW_AFTER`], so a fast
/// collection never flashes. The frames go to stderr and the progress
/// target hides itself away from a terminal, so a pipe carries no frames.
/// Dropping the guard wakes the thread, clears the line, and ends it.
pub struct Spinner {
    done:   Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>
}

impl Spinner {
    /// Start the spinner for a collection with the given label.
    #[must_use]
    pub fn start(label: &str) -> Self {
        let done = Arc::new(AtomicBool::new(false));
        let worker = thread::spawn({
            let done = Arc::clone(&done);
            let label = label.to_string();
            move || {
                let opened = Instant::now();
                while opened.elapsed() < SHOW_AFTER && !done.load(Ordering::Relaxed) {
                    thread::sleep(POLL);
                }
                if done.load(Ordering::Relaxed) {
                    return;
                }
                let bar = ProgressBar::new_spinner();
                bar.set_style(ProgressStyle::default_spinner());
                bar.set_message(label);
                bar.enable_steady_tick(POLL);
                while !done.load(Ordering::Relaxed) {
                    thread::sleep(POLL);
                }
                bar.finish_and_clear();
            }
        });
        Self {
            done,
            worker: Some(worker)
        }
    }
}

impl Drop for Spinner {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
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
}
