// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The commands that work with the running server.

use std::io::Write;

use crate::{
    cli::args::{ModelsCmd, StatusArgs, server::EngineArgs},
    config::Config,
    error::AppResult,
    server::server_status
};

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
    let colors = crate::cli::output::scheme();

    crate::server::status::print_cli(colors);
    println!();

    let (machine, check) = crate::system::report::detect_and_check(config.models_dir.as_deref());
    crate::system::report::print_machine(&machine, colors);
    println!();
    if crate::system::report::print_unmet(&check, colors) {
        println!();
    }

    let interval = args.watch.filter(|seconds| *seconds > 0);
    loop {
        if interval.is_some() {
            print!("\x1b[2J\x1b[H");
            std::io::stdout().flush()?;
        }
        let status = server_status(config).await?;
        status.print(colors, args.detailed);
        let Some(seconds) = interval else {
            return Ok(());
        };
        tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
    }
}

/// Start the server, with the last used model when the settings autoload it.
///
/// # Errors
///
/// Returns an error when the server cannot be started.
pub async fn start(config: &Config) -> AppResult<()> {
    let autoload = config.halogen_autoload_model.unwrap_or(false)
        && crate::server::running_model_key()?.is_none();

    if autoload && let Some(key) = crate::server::last_used_model() {
        crate::cli::output::info(&format!(
            "Autoload: the server starts with {} — the last used model.",
            key.label()
        ));
        return crate::cli::handlers::models::run(
            config,
            ModelsCmd::Use {
                model:  Some(key.to_string()),
                force:  false,
                detach: false,
                engine: EngineArgs::default()
            },
            crate::cli::output::scheme()
        )
        .await;
    }

    crate::server::start_server_only(config).await
}

/// Stop the running server.
///
/// # Errors
///
/// Returns an error when the server cannot be stopped.
pub async fn stop(_config: &Config) -> AppResult<()> {
    crate::server::stop_server().await?;
    crate::cli::output::hint(
        "Next: start the server without a model — `hfs start`, or load a model — `hfs model use qwen4-35b`"
    );
    Ok(())
}
