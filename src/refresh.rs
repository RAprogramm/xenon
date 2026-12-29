// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Upgrade — apply what `xenon update` found: engine, models, sidecars, and
//! the CLI binary.

pub mod engine;
pub mod image;
pub mod models;
pub mod prune;
pub mod quant_switch;
pub mod sidecars;
pub mod stale;
pub mod weights_recheck;

pub use engine::{engine_changed, upgrade_engine, upgrade_target};
pub use models::upgrade_models;
pub use sidecars::upgrade_npu;
pub use stale::{find_stale_folders, prompt_prune_stale_folders};

/// The parts of the machine an upgrade covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpgradeScope {
    /// The engine image.
    Engine,
    /// The model files.
    Models,
    /// The NPU sidecar models.
    Npu,
    /// The CLI binary.
    Cli
}

/// What an upgrade covers.
#[derive(Debug, Clone, Default)]
pub struct UpgradeOptions {
    /// The parts the upgrade touches. A full upgrade names every part.
    pub scopes:         Vec<UpgradeScope>,
    /// Whether the command named no scope flags. A full upgrade runs every
    /// scope, and a failing CLI build warns instead of failing the run.
    pub all_scopes:     bool,
    /// A specific image tag to pull.
    pub image_override: Option<String>,
    /// Apply without the questions.
    pub yes:            bool,
    /// Print what the upgrade would change and change nothing.
    pub dry_run:        bool
}
