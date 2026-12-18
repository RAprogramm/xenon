// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The commands that work with the running server.

use std::io::Write;

use crate::{
    cli::args::{ModelsCmd, StatusArgs, server::EngineArgs},
    config::Config,
    error::AppResult,
    server::server_status,
};

/// Show the server status.
///
/// The report is about the machine and the engine: what the machine is,
/// whether the server runs, which version, when the updates were checked
/// last. The models have their own report, `xenon model status`. With
/// `--json` the same facts go out as one machine-readable document.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
/// * `args` — the detailed, watch, and json flags.
///
/// # Errors
///
/// Returns an error when the server status cannot be read.
pub async fn status(config: &Config, args: StatusArgs) -> AppResult<()> {
    if args.json {
        return status_json(config).await;
    }
    status_human(config, args).await
}

/// Print the status as one JSON document and exit.
///
/// The document carries the schema version, the raw facts, and the warnings
/// with their codes. A failure prints the error body on stdout, and the
/// command still exits nonzero with its diagnostics on stderr.
///
/// # Errors
///
/// Returns an error when the report cannot be built.
async fn status_json(config: &Config) -> AppResult<()> {
    match crate::server::status::build_status_report(config).await {
        Ok(report) => crate::cli::report::print_json(&report),
        Err(error) => {
            crate::cli::report::print_error_json(&error);
            Err(error)
        }
    }
}

/// Print the status for the eye: the warnings on top, the flat sections
/// below, and the watch loop when asked.
///
/// # Errors
///
/// Returns an error when the server status cannot be read.
async fn status_human(config: &Config, args: StatusArgs) -> AppResult<()> {
    let colors = crate::cli::output::scheme();
    let (machine, check) = crate::system::report::detect_and_check(config.models_dir.as_deref());

    let interval = args.watch.filter(|seconds| *seconds > 0);
    loop {
        let status = server_status(config).await?;
        if interval.is_some() && atty::is(atty::Stream::Stdout) {
            print!("\x1b[2J\x1b[H");
            std::io::stdout().flush()?;
        }

        crate::server::status::print_cli(colors);
        let warnings = crate::server::status::collect_warnings(
            &status,
            &check,
            crate::dev::install::staleness().as_deref(),
        );
        crate::cli::report::print_warnings(&warnings, colors);
        println!();

        crate::system::report::print_machine_flat(&machine, colors);
        println!();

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
                model: Some(key.to_string()),
                force: false,
                detach: false,
                engine: EngineArgs::default(),
            },
            crate::cli::output::scheme(),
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
        "Next: start the server without a model — `xenon start`, or load a model — `xenon model use qwen4-35b`",
    );
    Ok(())
}
