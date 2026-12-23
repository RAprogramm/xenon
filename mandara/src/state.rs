// SPDX-FileCopyrightText: Copyright 2026 RAprogramm
// <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The plugin state: the pipeline stage, the tabs and the cached documents.

use std::cell::RefCell;

use num_traits::ToPrimitive;

use crate::{files::Status, mandara::plugin::host};

/// Where the file pipeline is: one broker request in flight at a time.
#[derive(Clone, Default)]
pub enum Stage {
    /// Nothing in flight.
    #[default]
    Idle,
    /// Waiting for the granted folders.
    Folders,
    /// Waiting for the entries of one folder; the rest queue up.
    Entries {
        /// The folders left to try.
        queue: Vec<String>
    },
    /// Waiting for the status file; the log file waits for it.
    StatusRead {
        /// The log file's handle, 0 when missing.
        log_handle: u64,
        /// The log file's size.
        log_size:   u64
    },
    /// Waiting for the log tail.
    LogRead
}

/// Which half of a surface is on screen.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Status,
    Model,
    Log
}

/// The tab a choice value names.
pub fn tab_of(value: &str) -> Tab {
    match value {
        "log" => Tab::Log,
        "model" => Tab::Model,
        _ => Tab::Status
    }
}

/// The choice value of a tab.
pub const fn tab_name(tab: Tab) -> &'static str {
    match tab {
        Tab::Status => "status",
        Tab::Model => "model",
        Tab::Log => "log"
    }
}

/// Everything the views remember between calls: small, nothing that grows.
#[derive(Default)]
pub struct State {
    /// The last status document, cached across restarts in storage.
    pub status:     Option<Status>,
    /// The last log tail.
    pub log:        String,
    /// The pipeline stage.
    pub stage:      Stage,
    /// The request the pipeline waits for.
    pub pending:    Option<u64>,
    /// When the last full fetch finished.
    pub fetched_ms: u64,
    /// When the pipeline may ask again after a problem.
    pub retry_at:   u64,
    /// The last problem or hint for the footer.
    pub note:       String,
    /// The open desktop widget tab.
    pub tab:        Tab,
    /// The open panel tab.
    pub panel_tab:  Tab,
    /// Whether the NPU sidecar list is expanded.
    pub npu_open:   bool
}

thread_local! {
    pub static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

/// The refresh interval from the `refresh_s` setting, in milliseconds.
pub fn interval_ms() -> u32 {
    let seconds = host::setting("refresh_s")
        .as_deref()
        .and_then(|value| value.trim().parse::<f64>().ok())
        .unwrap_or(5.0);
    (seconds.clamp(2.0, 60.0) * 1000.0)
        .round()
        .to_u32()
        .unwrap_or(0)
}
