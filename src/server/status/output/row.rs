// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>

// SPDX-License-Identifier: MIT

//! The rows the answer lists: one model row, the state it reports, and the
//! search status beside it.

use crate::{
    config::Config,
    registry::upstream::{EngineUpdate, engine_update}
};

/// The state a models row reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelRowState {
    /// The main model, ready and answering.
    Ready,
    /// A model the engine holds in memory right now.
    Resident,
    /// A model the server serves that loads on its first request.
    OnRequest
}

/// The memory a row reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowMemory {
    /// The memory read, in bytes.
    Bytes(u64),
    /// No reading exists: no weights size and no live read.
    Unknown,
    /// The live read failed; the memory is unknown, not absent.
    Unreadable
}

/// One loaded model row, built once and rendered by both status printers.
#[derive(Debug, Clone)]
pub struct ModelRow {
    /// The machine-readable id of the model.
    pub id:           String,
    /// The name the terminal shows.
    pub label:        String,
    /// The state of the row.
    pub state:        ModelRowState,
    /// The memory the model takes.
    pub memory:       RowMemory,
    /// The command that stops the model, or an em dash when there is
    /// nothing to stop.
    pub stop_command: String,
    /// The weights folder the model runs from, when it is an added model.
    pub source:       Option<String>
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SearchStatus {
    Running,
    Unreachable,
    #[default]
    Stopped,
    NotSetup
}

/// The image update the upstream registry carries over the configured image.
///
/// The single source of the verdict lives in the registry; the status only
/// renders it. An update or an image ahead of stable answers `Some`; the
/// verdicts that ask for no line answer `None`.
pub fn image_update_hint(config: &Config) -> Option<EngineUpdate> {
    match engine_update(config) {
        verdict @ (EngineUpdate::Available(_) | EngineUpdate::Ahead(_)) => Some(verdict),
        EngineUpdate::Current | EngineUpdate::NotChecked => None
    }
}
