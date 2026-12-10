// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Upgrade — apply what `hfs update` found: engine, models, sidecars.

pub mod api_key;
pub mod engine;
pub mod image;
pub mod models;
pub mod prune;
pub mod quant_switch;
pub mod sidecars;
pub mod weights_recheck;

pub use engine::upgrade_engine;
pub use models::upgrade_models;
pub use sidecars::upgrade_npu;

/// The parts of the machine an upgrade covers.
#[derive(Debug, Clone, Default)]
pub struct UpgradeScopes {
    /// Update the engine image.
    pub engine: bool,
    /// Update the model files.
    pub models: bool,
    /// Fetch the missing NPU models.
    pub npu:    bool
}

/// What an upgrade covers.
#[derive(Debug, Clone, Default)]
pub struct UpgradeOptions {
    /// The parts the upgrade touches.
    pub scopes:         UpgradeScopes,
    /// A specific image tag to pull.
    pub image_override: Option<String>,
    /// Apply without the questions.
    pub yes:            bool
}
