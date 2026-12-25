// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The model commands: install one, add them from a source, remove one,
//! switch to one, and see the size the download of a model takes.
//!
//! Every command that changes the machine takes `--dry-run`, and the
//! `dry_run` module holds the description each one prints under it.

use crate::{
    config::Config,
    error::AppResult,
    server::{UseOptions, use_model}
};

mod add;
mod dry_run;
mod install;
mod remove;

pub use add::add_models;
pub use install::{estimate_download_size, install_local_model, install_model};
pub use remove::{remove_local_model, remove_model};

/// Switch to a model (smart: handles NPU, stops current, waits for ready).
///
/// # Errors
///
/// Returns an error when the current model cannot stop, the new model cannot
/// start, or the model is unknown.
pub async fn switch_model(
    config: &Config,
    model: Option<String>,
    force: bool,
    detach: bool,
    engine: crate::cli::args::server::EngineKnobs
) -> AppResult<()> {
    use_model(
        config,
        UseOptions {
            model,
            force,
            detach,
            engine
        }
    )
    .await
}
