// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The commands that work with the running server.

use crate::{cli::args::StatusArgs, config::Config, error::AppResult, server::server_status};

/// Show the server status.
///
/// The report is about the machine and the engine: what the machine is,
/// whether the server runs, which version, when the updates were checked
/// last. The models have their own report, `hfs model status`.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
/// * `_args` — the status flags.
///
/// # Errors
///
/// Returns an error when the server status cannot be read.
pub async fn status(config: &Config, _args: StatusArgs) -> AppResult<()> {
    let colors = crate::cli::output::init_colors();

    let machine = crate::system::machine::detect(config.models_dir.as_deref());
    crate::system::report::print_machine(&machine, &colors);
    println!();
    let check = crate::system::check::check(&machine);
    if crate::system::report::print_unmet(&check, &colors) {
        println!();
    }

    let status = server_status(config).await?;
    status.print(&colors);

    println!();
    crate::cli::output::hint(
        "Next: the models — `hfs model status`, the table — `hfs model list`, load one — `hfs model use qwen4-35b`"
    );
    Ok(())
}

/// Stop the running server.
///
/// # Errors
///
/// Returns an error when the server cannot be stopped.
pub async fn stop(_config: &Config) -> AppResult<()> {
    crate::server::stop_server().await?;
    crate::cli::output::hint(
        "Next: start the server alone — `hfs start`, or load a model — `hfs model use qwen4-35b`"
    );
    Ok(())
}
