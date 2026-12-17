// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! NPU autostart management

use std::path::PathBuf;

use crate::{
    cli::output::{info, ok},
    config::Config,
    error::{AppError, AppResult},
    system::systemd::{systemctl, unit_dir, user_systemd_reachable}
};

const SERVICE_NAME: &str = "halogen-flash.service";

/// The path of the autostart unit.
fn unit_path() -> PathBuf {
    unit_dir().join(SERVICE_NAME)
}

/// Show autostart status
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn autostart_status(_config: &Config) -> AppResult<()> {
    use crate::cli::output::{field, heading, scheme};

    let path = unit_path();

    heading(scheme(), "Autostart — the server at login");

    if !path.exists() {
        field(
            "Autostart",
            "off — start it yourself after a boot: `xenon start`"
        );
        return Ok(());
    }

    let content = std::fs::read_to_string(&path)?;
    let target = content
        .lines()
        .find(|l| l.starts_with("ExecStart="))
        .and_then(|l| l.strip_prefix("ExecStart="))
        .and_then(|l| l.split_whitespace().next())
        .map(String::from);

    if let Some(target) = target
        && !std::path::Path::new(&target).exists()
    {
        field(
            "Autostart",
            &format!("on, but it starts {target}, which is not there anymore")
        );
        crate::cli::output::info("Rewrite it: `xenon npu autostart on`");
        return Ok(());
    }

    if !user_systemd_reachable().await {
        field(
            "Autostart",
            "the unit is there, but this machine has no user systemd"
        );
        return Ok(());
    }

    if systemctl(&["is-enabled", SERVICE_NAME]).await.is_ok() {
        field("Autostart", "on — the server starts at login");
    } else {
        field("Autostart", "the unit is there but not enabled");
        crate::cli::output::info("Enable it: `xenon npu autostart on`");
    }

    Ok(())
}

/// Enable autostart
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn autostart_enable(_config: &Config) -> AppResult<()> {
    if !user_systemd_reachable().await {
        return Err(AppError::Generic {
            message: "This machine has no user systemd, so autostart cannot be set up."
                .to_string()
        });
    }

    let path = unit_path();

    std::fs::create_dir_all(unit_dir())?;

    let script_path = std::env::current_exe()?;
    let script_path = script_path.to_string_lossy();

    let content = format!(
        "[Unit]
Description=Halogen Flash (starts the server at login)
Wants=network-online.target
After=network-online.target
StartLimitIntervalSec=600
StartLimitBurst=4

[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart={script_path} start
TimeoutStartSec=900
Restart=on-failure
RestartSec=30

[Install]
WantedBy=default.target
"
    );

    std::fs::write(&path, content)?;

    systemctl(&["daemon-reload"]).await?;
    systemctl(&["enable", SERVICE_NAME]).await?;

    if crate::server::running_model_key()?.is_some() {
        info("The server starts at login now. Undo: `xenon npu autostart off`");
        info("A full model runs now, so nothing changes until the next boot.");
    } else {
        systemctl(&["start", SERVICE_NAME]).await?;
        ok("The server is up now and at every login. Undo: `xenon npu autostart off`");
    }

    Ok(())
}

/// Disable autostart
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn autostart_disable() -> AppResult<()> {
    systemctl(&["disable", "--now", SERVICE_NAME]).await?;

    let path = unit_path();
    if path.exists() {
        std::fs::remove_file(&path)?;
    }

    systemctl(&["daemon-reload"]).await?;

    ok("Autostart is off.");
    Ok(())
}
