// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The command surface of the window: the events the app loop receives,
//! the threads that carry commands to the shared control layer, and the
//! config-change record the confirmation strip shows.
//!
//! The window state itself lives in [`crate::app::UiState`]; this module
//! carries commands away from the UI thread and their outcomes back as
//! events.

use std::{collections::HashSet, sync::Arc, thread};

use tokio::sync::mpsc::Sender;
use xenon::control::{self, Command};

use crate::snapshot::Snapshot;

/// One update the app loop applies to the window state.
#[derive(Debug)]
pub enum Event {
    /// The poll tick answered: a fresh snapshot, or the reason it could
    /// not answer.
    Snapshot(Result<Arc<Snapshot>, String>),
    /// A command finished. `None` means it succeeded; the string is the
    /// error the control layer reported.
    Command(Option<String>)
}

/// Runs one command on a thread of its own and publishes its outcome.
///
/// The control layer serialises: a command handed over while another still
/// runs queues behind it inside the executor, and the UI gates clicks on
/// its own busy flag before reaching here.
pub fn run_command(command: Command, events: Sender<Event>) {
    thread::spawn(move || {
        control::apply(&command);
        let _ = events.blocking_send(Event::Command(control::last_error()));
    });
}

/// Runs a batch of commands on one thread and publishes the first error,
/// or `None` once every command succeeded.
///
/// The confirmation strip hands its whole queue over, so the batch applies
/// under one busy window instead of one per key.
pub fn run_batch(commands: Vec<Command>, events: Sender<Event>) {
    thread::spawn(move || {
        let mut error = None;
        for command in &commands {
            control::apply(command);
            error = control::last_error();
            if error.is_some() {
                break;
            }
        }
        let _ = events.blocking_send(Event::Command(error));
    });
}

/// One config change the queue holds, waiting for the confirmation
/// strip to be answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingChange {
    /// The config key the change writes. A second change on the same
    /// key replaces the first instead of stacking.
    pub key:     String,
    /// The line the strip shows: what changes and to what.
    pub label:   String,
    /// The command the confirm button writes.
    pub command: Command
}

impl PendingChange {
    /// The value the change writes, for commands that carry one.
    #[must_use]
    pub fn value(&self) -> Option<&str> {
        match &self.command {
            Command::SetField {
                value, ..
            } => Some(value),
            _ => None
        }
    }
}

/// The config key the NPU selection writes.
pub const NPU_KEY: &str = "halogen_npu_models";

/// The NPU model list as one comma-separated config value, names sorted
/// so the written line never reshuffles between two clicks.
#[must_use]
pub fn join_npu<S: std::hash::BuildHasher>(names: &HashSet<String, S>) -> String {
    let mut sorted: Vec<&str> = names.iter().map(String::as_str).collect();
    sorted.sort_unstable();
    sorted.join(",")
}

/// The NPU model list read back from its config value.
#[must_use]
pub fn split_npu(value: &str) -> HashSet<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(String::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use xenon::control::Command;

    use super::{Event, join_npu, run_batch, run_command, split_npu};

    #[test]
    fn the_npu_list_round_trips_through_one_config_value() {
        let names = HashSet::from(["a".to_string(), "b".to_string()]);
        let value = join_npu(&names);
        assert_eq!(value, "a,b");
        let names = split_npu(&value);
        assert_eq!(names.len(), 2);
        assert!(names.contains("a"));
        assert!(names.contains("b"));
    }

    #[test]
    fn an_empty_npu_list_reads_back_as_no_models() {
        assert!(split_npu("").is_empty());
        assert!(split_npu(" , ").is_empty());
    }

    #[test]
    fn a_finished_command_publishes_a_success_outcome() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        run_command(Command::Navigate("test".to_string()), tx);
        let outcome = rx.blocking_recv().expect("the outcome arrives");
        assert!(matches!(outcome, Event::Command(None)));
    }

    #[test]
    fn a_batch_publishes_one_outcome_for_every_command() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let commands = vec![
            Command::Navigate("first".to_string()),
            Command::Navigate("second".to_string()),
        ];
        run_batch(commands, tx);
        let outcome = rx.blocking_recv().expect("the batch outcome arrives");
        assert!(matches!(outcome, Event::Command(None)));
        assert!(rx.blocking_recv().is_none(), "one outcome per batch");
    }
}
