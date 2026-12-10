// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The commands that work with the running server.

use std::io::Write;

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
/// * `args` — the detailed and watch flags.
///
/// # Errors
///
/// Returns an error when the server status cannot be read.
pub async fn status(config: &Config, args: StatusArgs) -> AppResult<()> {
    let colors = crate::cli::output::init_colors();

    let machine = crate::system::machine::detect(config.models_dir.as_deref());
    crate::system::report::print_machine(&machine, &colors);
    println!();
    let check = crate::system::check::check(&machine);
    if crate::system::report::print_unmet(&check, &colors) {
        println!();
    }

    let interval = args.watch.filter(|seconds| *seconds > 0);
    loop {
        if interval.is_some() {
            print!("\x1b[2J\x1b[H");
            std::io::stdout().flush()?;
        }
        let status = server_status(config).await?;
        status.print(&colors, args.detailed);
        let Some(seconds) = interval else {
            return Ok(());
        };
        tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
    }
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
