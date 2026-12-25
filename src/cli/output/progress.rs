// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The one line a long call keeps on the screen.
//!
//! A pull of gigabytes takes minutes, and podman reports it one layer at a
//! time — a stream of lines that say nothing a reader can act on. The ticker
//! writes a single line, rewrites it every second with the time the call has
//! taken, and erases it when the caller is done, so the report line that
//! follows starts on a clean screen. A pipe that is no terminal gets the line
//! printed once and never rewritten.

use std::{
    io::{IsTerminal, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering}
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant}
};

/// How often the line is rewritten while the call runs.
const TICK: Duration = Duration::from_secs(1);

/// A line that keeps the reader posted while a long call runs.
///
/// The line disappears when the guard goes out of scope: hold it for as long
/// as the call runs and let it drop the moment the call answers.
pub struct Ticker {
    screen: bool,
    stop:   Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>
}

impl Ticker {
    /// Put the line on the screen and keep it there until the guard drops.
    #[must_use]
    pub fn start(message: &str) -> Ticker {
        let screen = std::io::stderr().is_terminal();
        if !screen {
            eprintln!("{message}");
        }
        let stop = Arc::new(AtomicBool::new(false));
        let worker = screen.then(|| {
            let stop = Arc::clone(&stop);
            let message = message.to_string();
            thread::spawn(move || {
                let started = Instant::now();
                while !stop.load(Ordering::Relaxed) {
                    let mut screen = std::io::stderr();
                    let _ = screen.write_all(line(&message, started.elapsed()).as_bytes());
                    let _ = screen.flush();
                    thread::sleep(TICK);
                }
            })
        });
        Ticker {
            screen,
            stop,
            worker
        }
    }
}

impl Drop for Ticker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        if self.screen {
            let _ = std::io::stderr().write_all(b"\r\x1b[2K");
            let _ = std::io::stderr().flush();
        }
    }
}

/// The line the screen shows: the message and the time the call has taken.
fn line(message: &str, elapsed: Duration) -> String {
    format!("\r\x1b[2K{message} {}s", elapsed.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_clears_the_screen_and_names_the_time() {
        assert_eq!(
            line("Downloading", Duration::from_secs(65)),
            "\r\x1b[2KDownloading 65s"
        );
        assert_eq!(
            line("Downloading", Duration::ZERO),
            "\r\x1b[2KDownloading 0s"
        );
    }
}
