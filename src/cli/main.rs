// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! CLI main dispatcher.

use std::fs::create_dir_all;

use crate::{
    cli::{
        args::{Cli, Commands, ConfigCmd, IntegrationsCmd, ModelsCmd, NpuCommand, SearchCommand},
        handlers,
        output::{init_colors, ok, refuse_questions, warn}
    },
    completions::{install, print},
    config::{Config, loader::generate_api_key, set_private_permissions, source_path},
    error::{AppError, AppResult},
    mcp::run as mcp_run,
    registry::{model_dir, models::ModelKey, upstream::ensure_fresh},
    setup::writer::write_config
};

/// Run the CLI.
///
/// # Errors
///
/// Returns an error when the requested command fails.
pub async fn run(cli: Cli) -> AppResult<()> {
    let colors = init_colors();
    if cli.refuses_questions() {
        refuse_questions();
    }
    let cmd = cli.effective_command();
    let mut config = load_config_for_cmd(&cmd)?;
    if wants_registry_fetch(&cmd) {
        ensure_fresh(waits_for_first_fetch(&cmd)).await;
    }
    match cmd {
        Commands::Version(json) => handlers::version::run(json.json).await,
        Commands::Doctor(json) => handlers::doctor::run(json.json),
        Commands::Preset(preset_cmd) => handlers::preset::run(preset_cmd).await,
        Commands::Status(args) => handlers::server::status(&config, args).await,
        Commands::Start => handlers::server::start(&config).await,
        Commands::Stop => handlers::server::stop(&config).await,
        Commands::Model(models_cmd) => handlers::models::run(&config, models_cmd, &colors).await,
        Commands::Search(search_cmd) => handlers::search::run(&config, search_cmd).await,
        Commands::System(json) => handlers::system::system(&config, json.json),
        Commands::Init {
            lowvram,
            yes,
            ..
        } => handlers::setup::init(&config, lowvram, yes).await,
        Commands::Update => handlers::setup::update(&config).await,
        Commands::Upgrade {
            engine,
            models,
            npu,
            cli,
            image,
            yes,
            dry_run,
            ..
        } => {
            handlers::upgrade::run_up(
                &mut config,
                crate::refresh::UpgradeOptions {
                    scopes: upgrade_scopes(&[engine, models, npu, cli]),
                    image_override: image,
                    yes,
                    dry_run: dry_run.dry_run
                }
            )
            .await
        }
        Commands::Log {
            pretty
        } => handlers::log::show(pretty).await,
        Commands::Widget {
            timer,
            no_timer
        } => handlers::widget::run(&config, timer, no_timer).await,
        Commands::Voice {
            action
        } => handlers::voice::run(&config, action).await,
        Commands::Mcp => mcp_run(&config).await,
        Commands::Learn {
            force
        } => handlers::knowledge::run(&config, force).await,
        Commands::Completions(action) => match action {
            crate::cli::args::CompletionsAction::Install {
                shell
            } => {
                let Some(kind) = shell.or_else(crate::cli::args::ShellKind::detect) else {
                    return Err(AppError::InvalidArgument {
                        details: format!(
                            "cannot detect the shell. Name one: {}",
                            crate::completions::shell_names().join(", ")
                        )
                    });
                };
                install(kind)
            }
            other => other.shell().map_or(Ok(()), print)
        },
        Commands::Find {
            word,
            json
        } => handlers::find::run(&word, json.json),
        Commands::Schema {
            command
        } => handlers::schema::run(&command),
        Commands::Config(config_cmd) => run_config(&mut config, config_cmd).await,
        Commands::Integrations(integrations_cmd) => {
            handlers::integrations::run(&config, integrations_cmd)
        }
        Commands::Hook {
            kind
        } => handlers::integrations::hook(&kind),
        Commands::Dev(dev_cmd) => handlers::dev::run(dev_cmd)
    }
}

/// Run the settings command the caller chose.
///
/// # Errors
///
/// Returns an error when the settings action fails.
async fn run_config(config: &mut Config, config_cmd: ConfigCmd) -> AppResult<()> {
    match config_cmd {
        ConfigCmd::List {
            json,
            limit,
            fields
        } => handlers::config::list(config, json.json, limit.limit, &fields.fields),
        ConfigCmd::Get {
            key,
            json
        } => handlers::config::show(config, &key, json.json),
        ConfigCmd::Context {
            positions,
            json
        } => handlers::config::context::run(config, positions, json.json).await,
        ConfigCmd::Set {
            key,
            value
        } => handlers::config::set(config, &key, &value).await,
        ConfigCmd::RotateKey => handlers::config::rotate_key(config).await,
        ConfigCmd::Path => {
            handlers::config::path();
            Ok(())
        }
    }
}

/// The upgrade scopes the flags select; no flags means every scope.
fn upgrade_scopes(flags: &[bool]) -> Vec<crate::refresh::UpgradeScope> {
    use crate::refresh::UpgradeScope;
    let all = [
        UpgradeScope::Engine,
        UpgradeScope::Models,
        UpgradeScope::Npu,
        UpgradeScope::Cli
    ];
    let wanted: Vec<&UpgradeScope> = all
        .iter()
        .zip(flags.iter())
        .filter_map(|(scope, wanted)| wanted.then_some(scope))
        .collect();
    if wanted.is_empty() {
        return all.to_vec();
    }
    wanted.into_iter().copied().collect()
}

/// Whether the command refreshes the upstream registry itself.
///
/// The update, upgrade, and model list handlers read the upstream with a
/// full refresh of their own; a background refresh beside them would fetch
/// everything twice.
const fn refreshes_registry_itself(cmd: &Commands) -> bool {
    matches!(
        cmd,
        Commands::Update | Commands::Upgrade { .. } | Commands::Model(ModelsCmd::List { .. })
    )
}

/// Whether the background registry refresh is worth its fetch for this
/// command.
///
/// A command that answers from this machine alone has no use for the upstream:
/// the disk report reads the settings and the files.
const fn wants_registry_fetch(cmd: &Commands) -> bool {
    !refreshes_registry_itself(cmd) && !reads_only_this_machine(cmd)
}

/// Whether the command answers from this machine alone.
///
/// The disk report reads the settings and the files; the command search and
/// the schema read the command tree the binary already holds.
const fn reads_only_this_machine(cmd: &Commands) -> bool {
    matches!(
        cmd,
        Commands::Model(ModelsCmd::Unused { .. })
            | Commands::Find { .. }
            | Commands::Schema { .. }
    )
}

/// Whether the command may hold for the first registry fetch.
///
/// Only the setup does: it expects the network anyway, and a machine without
/// a cache answers from the embedded snapshot for one command otherwise.
const fn waits_for_first_fetch(cmd: &Commands) -> bool {
    matches!(cmd, Commands::Init { .. })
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
    if matches!(cmd, Commands::Init { .. }) {
        return load_config_for_setup();
    }
    let needs_config = !matches!(
        cmd,
        Commands::Hook { .. }
            | Commands::Dev(_)
            | Commands::Preset(_)
            | Commands::Version(_)
            | Commands::Doctor(_)
            | Commands::System(_)
            | Commands::Learn { .. }
            | Commands::Stop
            | Commands::Log { .. }
            | Commands::Widget { .. }
            | Commands::Completions(_)
            | Commands::Find { .. }
            | Commands::Schema { .. }
            | Commands::Config(
                ConfigCmd::List { .. }
                    | ConfigCmd::Path
                    | ConfigCmd::Get { .. }
                    | ConfigCmd::Context {
                        positions: None,
                        ..
                    }
            )
            | Commands::Search(SearchCommand::Status(_))
            | Commands::Integrations(IntegrationsCmd::Status)
            | Commands::Model(
                ModelsCmd::List { .. }
                    | ModelsCmd::Npu(
                        NpuCommand::List | NpuCommand::HostCheck | NpuCommand::HostInstall
                    )
                    | ModelsCmd::Unused { .. }
            )
    );
    let source = source_path();
    if source.exists() {
        return Ok(load_readable_config(&source));
    }
    if needs_config {
        return create_config(&source_path());
    }
    Ok(Config::default())
}

/// Load the configuration the setup writes into.
///
/// The setup writes into the file in the working directory when the user
/// keeps one there, and into the machine-level file otherwise.
///
/// # Returns
///
/// The loaded configuration.
///
/// # Errors
///
/// Returns an error when the configuration cannot be loaded.
fn load_config_for_setup() -> AppResult<Config> {
    let path = source_path();
    let mut config = if path.exists() {
        load_readable_config(&path)
    } else {
        Config::from_environment()?
    };
    config.source_path = Some(path);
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
            warn(&format!(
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
        config.port = Some(Config::DEFAULT_PORT);
    }
    if config.models_dir.is_none() {
        let dir = model_dir(ModelKey::Qwen, &config);
        config.models_dir = Some(dir);
    }
    if config.halogen_image.is_none() {
        config.halogen_image = Some(crate::config::images::HALOGEN_RECOMMENDED_IMAGE.to_string());
    }
    if config.halogen_api_key.is_none() {
        config.halogen_api_key = Some(generate_api_key()?);
    }
    config.source_path = Some(path.to_path_buf());
    if write_machine_config(&config, path).is_ok() {
        ok(&format!(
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
        create_dir_all(parent)?;
        set_private_permissions(parent)?;
    }
    write_config(config)
}
