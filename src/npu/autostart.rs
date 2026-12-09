// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! NPU autostart management

use crate::cli::output::{info, ok};
use crate::config::Config;
use crate::error::AppResult;
use std::path::PathBuf;

const SERVICE_NAME: &str = "halogen-flash.service";

/// Get the systemd user unit path
fn unit_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/"))
        .join(".config/systemd/user")
        .join(SERVICE_NAME)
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
            "off — start them yourself after a boot: `hfs npu serve`",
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
            &format!("on, but it starts {target}, which is not there anymore"),
        );
        crate::cli::output::info("Rewrite it: `hfs npu autostart on`");
        return Ok(());
    }

    let output = tokio::process::Command::new("systemctl")
        .args(["--user", "is-enabled", SERVICE_NAME])
        .output()
        .await?;

    if output.status.success() {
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
    let unit_dir = dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/"))
        .join(".config/systemd/user");
    let path = unit_dir.join(SERVICE_NAME);

    std::fs::create_dir_all(&unit_dir)?;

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

    tokio::process::Command::new("systemctl")
        .args(["--user", "daemon-reload"])
        .status()
        .await?;

    tokio::process::Command::new("systemctl")
        .args(["--user", "enable", SERVICE_NAME])
        .status()
        .await?;

    if crate::server::running_model_key()?.is_some() {
        info("The NPU models start at login now. Undo: `hfs npu autostart off`");
        info("A full model runs now, so nothing changed until the next boot.");
    } else {
        tokio::process::Command::new("systemctl")
            .args(["--user", "start", SERVICE_NAME])
            .status()
            .await?;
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
    tokio::process::Command::new("systemctl")
        .args(["--user", "disable", "--now", SERVICE_NAME])
        .status()
        .await?;

    let path = unit_path();
    if path.exists() {
        std::fs::remove_file(&path)?;
    }

    tokio::process::Command::new("systemctl")
        .args(["--user", "daemon-reload"])
        .status()
        .await?;

    ok("Autostart is off.");
    Ok(())
}
