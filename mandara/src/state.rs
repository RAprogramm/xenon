//! The plugin state: the pipeline stage, the tabs and the cached documents.

use std::cell::RefCell;

use crate::{files::Status, mandara::plugin::host};

/// Where the file pipeline is: one broker request in flight at a time.
#[derive(Clone, Default)]
pub(crate) enum Stage {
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
pub(crate) enum Tab {
    #[default]
    Status,
    Model,
    Log
}

/// The tab a choice value names.
pub(crate) fn tab_of(value: &str) -> Tab {
    match value {
        "log" => Tab::Log,
        "model" => Tab::Model,
        _ => Tab::Status
    }
}

/// The choice value of a tab.
pub(crate) fn tab_name(tab: Tab) -> &'static str {
    match tab {
        Tab::Status => "status",
        Tab::Model => "model",
        Tab::Log => "log"
    }
}

/// Everything the views remember between calls: small, nothing that grows.
#[derive(Default)]
pub(crate) struct State {
    /// The last status document, cached across restarts in storage.
    pub(crate) status:     Option<Status>,
    /// The last log tail.
    pub(crate) log:        String,
    /// The pipeline stage.
    pub(crate) stage:      Stage,
    /// The request the pipeline waits for.
    pub(crate) pending:    Option<u64>,
    /// When the last full fetch finished.
    pub(crate) fetched_ms: u64,
    /// When the pipeline may ask again after a problem.
    pub(crate) retry_at:   u64,
    /// The last problem or hint for the footer.
    pub(crate) note:       String,
    /// The open desktop widget tab.
    pub(crate) tab:        Tab,
    /// The open panel tab.
    pub(crate) panel_tab:  Tab,
    /// Whether the NPU sidecar list is expanded.
    pub(crate) npu_open:   bool
}

thread_local! {
    pub(crate) static STATE: RefCell<State> = RefCell::new(State::default());
}

pub(crate) fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

/// The refresh interval from the `refresh_s` setting, in milliseconds.
pub(crate) fn interval_ms() -> u32 {
    let seconds = host::setting("refresh_s")
        .as_deref()
        .and_then(|value| value.trim().parse::<f64>().ok())
        .unwrap_or(5.0);
    (seconds.clamp(2.0, 60.0) * 1000.0) as u32
}
