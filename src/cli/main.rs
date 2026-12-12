// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! CLI main dispatcher.

use crate::{
    cli::{
        args::{Cli, Commands, ConfigCmd, IntegrationsCmd, ModelsCmd, NpuCommand, SearchCommand},
        handlers,
        output::init_colors
    },
    config::{Config, config_fallback_path},
    error::AppResult
};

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
        Commands::Start => crate::server::start_server_only(&config).await,
        Commands::Stop => handlers::server::stop(&config).await,
        Commands::Model(models_cmd) => handlers::models::run(&config, models_cmd, &colors).await,
        Commands::Npu(npu_cmd) => crate::npu::execute_npu(&config, npu_cmd).await,
        Commands::Search(search_cmd) => handlers::search::run(&config, search_cmd).await,
        Commands::System => handlers::system::system(&config),
        Commands::Init {
            lowvram,
            yes
        } => handlers::setup::init(&config, lowvram, yes).await,
        Commands::Update => handlers::setup::update(&config).await,
        Commands::Upgrade {
            engine,
            models,
            npu,
            image,
            yes
        } => {
            handlers::setup::upgrade(
                &mut config,
                crate::refresh::UpgradeOptions {
                    scopes: crate::refresh::UpgradeScopes {
                        engine,
                        models,
                        npu
                    },
                    image_override: image,
                    yes
                }
            )
            .await
        }
        Commands::Log {
            pretty
        } => handlers::log::show(pretty),
        Commands::Completions(action) => match action {
            crate::cli::args::CompletionsAction::Install {
                shell
            } => {
                let detected = shell.map_or_else(crate::completions::detect_shell, |kind| {
                    Ok(kind.as_str().to_string())
                })?;
                crate::completions::install(&detected)
            }
            other => other.shell().map_or(Ok(()), crate::completions::print)
        },
        Commands::Config(config_cmd) => match config_cmd {
            crate::cli::args::ConfigCmd::List => handlers::config::list(),
            crate::cli::args::ConfigCmd::Get {
                key
            } => handlers::config::get(&key),
            crate::cli::args::ConfigCmd::Set {
                key,
                value
            } => handlers::config::set(&mut config, &key, &value),
            crate::cli::args::ConfigCmd::Path => {
                handlers::config::path();
                Ok(())
            }
        },
        Commands::Integrations(integrations_cmd) => {
            handlers::integrations::run(&config, integrations_cmd)
        }
        Commands::Hook {
            kind
        } => handlers::integrations::hook(&kind),
        Commands::Dev(dev_cmd) => handlers::dev::run(dev_cmd)
    }
}

/// Load the configuration the command needs.
///
/// Commands that work without a configured machine fall back to the defaults
/// instead of failing. The repository commands are among them: CI and the git
/// hooks run in a checkout that holds no `config.env`.
///
/// The machine-level file is the home of the configuration. The file in the
/// working directory is an override the user may keep in a checkout; the tool
/// reads it but never writes it on its own.
///
/// # Errors
///
/// Returns an error when the command needs a configuration and no readable
/// configuration file exists.
fn load_config_for_cmd(cmd: &Commands) -> AppResult<Config> {
    let local = std::path::PathBuf::from("config.env");
    let fallback = config_fallback_path();

    if matches!(cmd, Commands::Init { .. }) {
        return load_config_for_setup(&local, &fallback);
    }

    let needs_config = !matches!(
        cmd,
        Commands::Hook { .. }
            | Commands::Dev(_)
            | Commands::System
            | Commands::Stop
            | Commands::Log { .. }
            | Commands::Completions(_)
            | Commands::Config(ConfigCmd::List | ConfigCmd::Path | ConfigCmd::Get { .. })
            | Commands::Search(SearchCommand::Status)
            | Commands::Integrations(IntegrationsCmd::Status)
            | Commands::Model(ModelsCmd::List { .. })
            | Commands::Npu(NpuCommand::List | NpuCommand::HostCheck | NpuCommand::HostInstall)
    );

    if !needs_config {
        return Ok(Config::load_with_fallback(&local, &fallback).unwrap_or_default());
    }

    if local.exists() {
        return Ok(load_readable_config(&local));
    }
    if fallback.exists() {
        return Ok(load_readable_config(&fallback));
    }

    create_config(&fallback)
}

/// Load the configuration the setup writes into.
///
/// The setup writes into the file in the working directory when the user
/// keeps one there, and into the machine-level file otherwise.
///
/// # Arguments
///
/// * `local` — the configuration file in the working directory.
/// * `fallback` — the machine-level configuration file.
///
/// # Returns
///
/// The loaded configuration.
///
/// # Errors
///
/// Returns an error when the configuration cannot be loaded.
fn load_config_for_setup(
    local: &std::path::Path,
    fallback: &std::path::Path
) -> AppResult<Config> {
    let path = if local.exists() { local } else { fallback };

    let mut config = if path.exists() {
        load_readable_config(path)
    } else {
        Config::from_environment()?
    };
    config.source_path = Some(path.to_path_buf());
    Ok(config)
}

/// Load a configuration file, falling back to the environment when the file
/// cannot be read or a value does not fit.
///
/// # Arguments
///
/// * `path` — the configuration file to read.
///
/// # Returns
///
/// The loaded configuration.
fn load_readable_config(path: &std::path::Path) -> Config {
    match Config::load_ignoring_unknown_keys(path) {
        Ok(config) => config,
        Err(error) => {
            crate::cli::output::warn(&format!(
                "The configuration at {} is unusable — the environment is used instead: {error}",
                path.display()
            ));
            Config::from_environment().unwrap_or_default()
        }
    }
}

/// Create the configuration file the machine runs on.
///
/// The file holds the keys of the machine: the API key, the port, the weights
/// directory. It is written with the values the environment carries and the
/// defaults for the rest, and only its owner can read it. A machine that
/// cannot write it runs on the environment alone.
///
/// # Arguments
///
/// * `path` — the machine-level configuration file to write.
///
/// # Returns
///
/// The configuration the machine runs on.
fn create_config(path: &std::path::Path) -> AppResult<Config> {
    let mut config = Config::from_environment()?;

    if config.bind_host.is_none() {
        config.bind_host = Some("127.0.0.1".to_string());
    }
    if config.port.is_none() {
        config.port = Some(8731);
    }
    if config.models_dir.is_none() {
        config.models_dir = Some(
            dirs::home_dir()
                .unwrap_or_else(|| std::path::PathBuf::from("/"))
                .join("models/halogen/qwen")
        );
    }
    if config.halogen_image.is_none() {
        config.halogen_image = Some(crate::config::images::HALOGEN_RECOMMENDED_IMAGE.to_string());
    }
    if config.halogen_api_key.is_none() {
        config.halogen_api_key = Some(crate::config::loader::generate_api_key()?);
    }
    config.source_path = Some(path.to_path_buf());

    if write_machine_config(&config, path).is_ok() {
        crate::cli::output::ok(&format!(
            "The settings are in {} now. Change them any time.",
            path.display()
        ));
        return Ok(config);
    }

    Ok(config)
}

/// Write the machine-level configuration file with private permissions.
///
/// # Arguments
///
/// * `config` — the configuration to write.
/// * `path` — the file to write.
///
/// # Returns
///
/// `Ok(())` when the file was written.
fn write_machine_config(config: &Config, path: &std::path::Path) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
        set_private_permissions(parent)?;
    }

    crate::setup::writer::write_config(config)
}

/// Set the permissions of a folder so only its owner reaches it.
///
/// # Arguments
///
/// * `path` — the folder to protect.
///
/// # Returns
///
/// `Ok(())` when the permissions were set.
fn set_private_permissions(path: &std::path::Path) -> AppResult<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(path)?.permissions();
        permissions.set_mode(0o700);
        std::fs::set_permissions(path, permissions)?;
    }
    Ok(())
}
