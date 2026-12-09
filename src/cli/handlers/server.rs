// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The commands that work with the running server.

use crate::{cli::args::StatusArgs, config::Config, error::AppResult, server::server_status};

/// Show the server status.
///
/// The report is about the server alone: what runs, which model, how fast,
/// what is stale. The machine and its requirements have their own command,
/// `hfs system`.
///
/// # Errors
///
/// Returns an error when the server status cannot be read.
pub async fn status(config: &Config, _args: StatusArgs) -> AppResult<()> {
    let colors = crate::cli::output::init_colors();
    let status = server_status(config).await?;
    status.print(&colors);
    Ok(())
}

/// Stop the running server.
///
/// # Errors
///
/// Returns an error when the server cannot be stopped.
pub async fn stop(_config: &Config) -> AppResult<()> {
    crate::server::stop_server().await
}

/// Restart the running or last used model.
///
/// The model comes back detached: the command stops it, starts it again in
/// the background, and waits until it answers.
///
/// # Errors
///
/// Returns an error when the server cannot be stopped or started again.
pub async fn restart(config: &Config) -> AppResult<()> {
    let running = crate::server::running_model_key()?;
    let last = crate::server::last_used_model();

    let model = running.or(last);

    crate::server::stop_server().await?;

    crate::server::use_model(
        config,
        crate::server::UseOptions {
            model,
            force: false,
            detach: false,
            engine: crate::server::EngineOptions::default()
        }
    )
    .await
}
