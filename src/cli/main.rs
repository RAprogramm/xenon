// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! CLI main dispatcher.

use crate::cli::args::{Cli, Commands, ModelsCmd, NpuCommand};
use crate::cli::handlers;
use crate::cli::output::init_colors;
use crate::config::{Config, config_fallback_path};
use crate::error::{AppError, AppResult};

/// Run the CLI.
///
/// # Errors
///
/// Returns an error when the requested command fails.
pub async fn run(cli: Cli) -> AppResult<()> {
    let colors = init_colors();
    let cmd = cli.effective_command();

    let mut config = load_config_for_cmd(&cmd)?;

    match cmd {
        Commands::Status(args) => handlers::server::status(&config, args).await,
        Commands::Use(args) => handlers::server::use_model(&config, args).await,
        Commands::Stop => handlers::server::stop(&config).await,
        Commands::Restart => handlers::server::restart(&config).await,
        Commands::Model(models_cmd) => handlers::models::run(&config, models_cmd, &colors).await,
        Commands::Npu(npu_cmd) => crate::npu::execute_npu(&config, npu_cmd).await,
        Commands::Search(search_cmd) => handlers::search::run(&config, search_cmd).await,
        Commands::Init => handlers::setup::init(&config),
        Commands::Setup { lowvram } => handlers::setup::setup(&mut config, lowvram).await,
        Commands::Refresh { image, verify } => {
            handlers::setup::refresh(&mut config, image, verify).await
        }
        Commands::Log => handlers::log::show(),
        Commands::Integrations(integrations_cmd) => {
            handlers::integrations::run(&config, integrations_cmd)
        }
        Commands::Hook { kind } => handlers::integrations::hook(&kind),
        Commands::Dev(dev_cmd) => handlers::dev::run(dev_cmd),
    }
}

/// Load the configuration the command needs.
///
/// Commands that work without a configured machine fall back to the defaults
/// instead of failing.
///
/// # Errors
///
/// Returns an error when the command needs a configuration and no readable
/// configuration file exists.
fn load_config_for_cmd(cmd: &Commands) -> AppResult<Config> {
    let local = std::path::PathBuf::from("config.env");
    let fallback = config_fallback_path();

    let needs_config = !matches!(
        cmd,
        Commands::Init
            | Commands::Setup { .. }
            | Commands::Hook { .. }
            | Commands::Integrations(crate::cli::args::IntegrationsCmd::Status)
            | Commands::Model(ModelsCmd::List { .. })
            | Commands::Npu(NpuCommand::List | NpuCommand::HostCheck | NpuCommand::HostInstall)
    );

    if !needs_config {
        return Ok(Config::load_with_fallback(&local, &fallback).unwrap_or_default());
    }

    if local.exists() {
        match Config::load_ignoring_unknown_keys(&local) {
            Ok(config) => Ok(config),
            Err(error) => {
                eprintln!("Warning: config has unknown keys, using defaults: {error}");
                Ok(Config::default())
            }
        }
    } else if fallback.exists() {
        match Config::load_ignoring_unknown_keys(&fallback) {
            Ok(config) => Ok(config),
            Err(error) => {
                eprintln!("Warning: config has unknown keys, using defaults: {error}");
                Ok(Config::default())
            }
        }
    } else {
        Err(AppError::ConfigNotFound {
            path: "config.env (run `hfs init` to set up)".to_string(),
        })
    }
}
