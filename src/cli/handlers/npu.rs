// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The NPU commands: the dispatch of every subcommand, and the autostart unit
//! that brings the server up at login.

use crate::{
    cli::{
        args::{AutostartAction, NpuCommand},
        output::{field, heading, info, ok, scheme}
    },
    config::Config,
    error::AppResult,
    npu::{
        AutostartEnableOutcome, AutostartState, autostart_disable, autostart_enable,
        autostart_status, stop_model
    },
    server::npu_serve::serve_npu
};

mod host;
mod models;

pub use models::print_model_check_results;

/// Execute one NPU command.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn execute_npu(config: &Config, cmd: NpuCommand) -> AppResult<()> {
    match cmd {
        NpuCommand::Status => models::npu_status(config).await,
        NpuCommand::List => models::list_npu_models(config).await,
        NpuCommand::Check {
            ids
        } => models::check_cmd(config, &ids).await,
        NpuCommand::Update {
            ids
        } => models::fetch_cmd(config, &ids).await,
        NpuCommand::Probe => host::probe_cmd(config).await,
        NpuCommand::HostCheck => host::host_check_cmd(config).await,
        NpuCommand::HostInstall => host::host_install_cmd().await,
        NpuCommand::Serve => serve_npu(config).await,
        NpuCommand::Stop {
            model
        } => stop_model(config, &model).await,
        NpuCommand::Autostart {
            action
        } => match action {
            AutostartAction::On => autostart_enable_cmd().await,
            AutostartAction::Off => autostart_disable_cmd().await,
            AutostartAction::Status => autostart_status_cmd().await
        }
    }
}

/// Show what the login autostart unit does.
async fn autostart_status_cmd() -> AppResult<()> {
    heading(scheme(), "Autostart — the server at login");
    match autostart_status().await? {
        AutostartState::Off => field(
            "Autostart",
            "off — start it yourself after a boot: `xenon start`"
        ),
        AutostartState::StaleTarget(target) => {
            field(
                "Autostart",
                &format!("on, but it starts {target}, which is not there anymore")
            );
            info("Rewrite it: `xenon model npu autostart on`");
        }
        AutostartState::NoSystemd => field(
            "Autostart",
            "the unit is there, but this machine has no user systemd"
        ),
        AutostartState::Enabled => field("Autostart", "on — the server starts at login"),
        AutostartState::UnitNotEnabled => {
            field("Autostart", "the unit is there but not enabled");
            info("Enable it: `xenon model npu autostart on`");
        }
    }
    Ok(())
}

/// Enable autostart and report what changed.
pub(super) async fn autostart_enable_cmd() -> AppResult<()> {
    match autostart_enable().await? {
        AutostartEnableOutcome::FullModelRunning => {
            info("The server starts at login now. Undo: `xenon model npu autostart off`");
            info("A full model runs now, so nothing changes until the next boot.");
        }
        AutostartEnableOutcome::Started => {
            ok("The server is up now and at every login. Undo: `xenon model npu autostart off`");
        }
    }
    Ok(())
}

/// Disable autostart and report it.
pub(super) async fn autostart_disable_cmd() -> AppResult<()> {
    autostart_disable().await?;
    ok("Autostart is off.");
    Ok(())
}
