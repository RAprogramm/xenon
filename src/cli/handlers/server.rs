// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The commands that work with the running server.

use crate::cli::args::{StatusArgs, UseArgs};
use crate::config::Config;
use crate::error::AppResult;
use crate::registry::models::ModelKey;
use crate::server::{RunOptions, run_model, server_status};

/// Show the server status.
///
/// The machine comes first: what the engine runs on decides what the numbers
/// mean, and the requirements say whether the engine can run here at all.
///
/// # Errors
///
/// Returns an error when the server status cannot be read.
pub async fn status(config: &Config, _args: StatusArgs) -> AppResult<()> {
    let colors = crate::cli::output::init_colors();
    let info = crate::system::machine::detect(config.models_dir.as_deref());
    crate::system::report::print_machine(&info, &colors);
    println!();

    let result = crate::system::check::check(&info);
    if crate::system::report::print_unmet(&result, &colors) {
        println!();
    }

    let status = server_status(config).await?;
    status.print(&colors);
    Ok(())
}

/// Start the server with the chosen model.
///
/// # Errors
///
/// Returns an error when the server cannot be started.
pub async fn use_model(config: &Config, args: UseArgs) -> AppResult<()> {
    let model = args
        .model
        .unwrap_or_else(|| crate::server::preferred_start_model(config).unwrap_or(ModelKey::Qwen));

    let options = RunOptions {
        model,
        log: args.engine.log,
        lowvram: args.engine.lowvram,
        explicit_model: args.model.is_some(),
    };

    run_model(config, options).await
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
/// # Errors
///
/// Returns an error when the server cannot be stopped or started again.
pub async fn restart(config: &Config) -> AppResult<()> {
    let running = crate::server::running_model_key()?;
    let last = crate::server::last_used_model();

    let model = running
        .or(last)
        .unwrap_or(crate::registry::models::ModelKey::Qwen);

    crate::server::stop_server().await?;

    let options = RunOptions {
        model,
        log: false,
        lowvram: false,
        explicit_model: true,
    };

    run_model(config, options).await
}
