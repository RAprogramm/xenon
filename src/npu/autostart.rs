// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! NPU autostart management

use std::path::PathBuf;

use crate::{
    cli::output::{info, ok},
    config::Config,
    error::{AppError, AppResult}
};

const SERVICE_NAME: &str = "halogen-flash.service";

/// The directory the user units of systemd live in.
fn unit_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/"))
        .join(".config/systemd/user")
}

/// The path of the autostart unit.
fn unit_path() -> PathBuf {
    unit_dir().join(SERVICE_NAME)
}

/// Whether the machine answers as a user systemd instance.
async fn user_systemd_reachable() -> bool {
    tokio::process::Command::new("systemctl")
        .args(["--user", "show-environment"])
        .output()
        .await
        .is_ok_and(|output| output.status.success())
}

/// Run one `systemctl --user` command and fail when it does not work.
///
/// # Arguments
///
/// * `args` — the command and its arguments, without `--user`.
///
/// # Errors
///
/// Returns an error when systemd cannot be reached or answers with a failure.
async fn systemctl(args: &[&str]) -> AppResult<()> {
    let output = tokio::process::Command::new("systemctl")
        .arg("--user")
        .args(args)
        .output()
        .await
        .map_err(|error| AppError::Generic {
            message: format!("systemctl did not answer: {error}")
        })?;

    if !output.status.success() {
        return Err(AppError::Generic {
            message: format!(
                "`systemctl --user {}` did not work: {}",
                args.join(" "),
                String::from_utf8_lossy(&output.stderr).trim()
            )
        });
    }

    Ok(())
}

/// Show autostart status
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn autostart_status(_config: &Config) -> AppResult<()> {
    use crate::cli::output::{field, heading, scheme};

    let path = unit_path();

    heading(scheme(), "Autostart — the NPU models at login");

    if !path.exists() {
        field(
            "Autostart",
            "off — start them yourself after a boot: `hfs npu serve`"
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
        crate::cli::output::info("Rewrite it: `hfs npu autostart on`");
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
        field("Autostart", "on — the NPU models start at login");
    } else {
        field("Autostart", "the unit is there but not enabled");
        crate::cli::output::info("Enable it: `hfs npu autostart on`");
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
Description=Halogen Flash (starts the NPU models named in config.env)
Wants=network-online.target
After=network-online.target
StartLimitIntervalSec=600
StartLimitBurst=4

[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart={script_path} npu serve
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
        info("The NPU models start at login now. Undo: `hfs npu autostart off`");
        info("A full model runs now, so nothing changed until the next boot.");
    } else {
        systemctl(&["start", SERVICE_NAME]).await?;
        ok("The NPU models are served now and at every login. Undo: `hfs npu autostart off`");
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
