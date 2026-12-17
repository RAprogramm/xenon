// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The refresh timer: the user systemd units that keep the widget files
//! current, and the entry point of the command.

use std::path::PathBuf;

use super::env::write_files;
use crate::{
    cli::output::{info, ok},
    config::Config,
    error::{AppError, AppResult},
    server
};

/// The unit the refresh runs under.
const SERVICE_NAME: &str = "xenon-widget.service";
/// The timer that triggers the refresh.
const TIMER_NAME: &str = "xenon-widget.timer";

/// Write the widget files, and manage the refresh timer when asked.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
/// * `timer` — install the timer that refreshes the files every 10 seconds.
/// * `no_timer` — remove the timer.
///
/// # Errors
///
/// Returns an error when the files cannot be written or systemd refuses.
pub async fn run(config: &Config, timer: bool, no_timer: bool) -> AppResult<()> {
    if no_timer {
        return remove_timer().await;
    }

    write_files(config).await?;

    if timer {
        install_timer().await
    } else {
        ok(&format!(
            "The widget files are in {}.",
            server::widget_dir().display()
        ));
        Ok(())
    }
}

/// The directory the user units of systemd live in.
fn unit_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/"))
        .join(".config/systemd/user")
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

/// Install the timer that refreshes the widget files every 10 seconds.
///
/// # Errors
///
/// Returns an error when systemd cannot be reached or the units cannot be
/// written or enabled.
async fn install_timer() -> AppResult<()> {
    if !user_systemd_reachable().await {
        return Err(AppError::Generic {
            message: "This machine has no user systemd, so the widget timer cannot be set up."
                .to_string()
        });
    }

    let exe = std::env::current_exe()?.to_string_lossy().to_string();
    std::fs::create_dir_all(unit_dir())?;

    let service = format!(
        "[Unit]\nDescription=Xenon (writes the widget status files)\n\n[Service]\nType=oneshot\nExecStart={exe} widget\n"
    );
    let timer = "[Unit]\nDescription=Xenon widget refresh\n\n[Timer]\nOnBootSec=10s\nOnUnitActiveSec=10s\nAccuracySec=1s\n\n[Install]\nWantedBy=timers.target\n";

    std::fs::write(unit_dir().join(SERVICE_NAME), service)?;
    std::fs::write(unit_dir().join(TIMER_NAME), timer)?;

    systemctl(&["daemon-reload"]).await?;
    systemctl(&["enable", "--now", TIMER_NAME]).await?;

    ok("The widget files refresh every 10 seconds. Undo: `xenon widget --no-timer`");
    Ok(())
}

/// Remove the widget refresh timer and its units.
///
/// # Errors
///
/// Returns an error when systemd refuses or the units cannot be removed.
async fn remove_timer() -> AppResult<()> {
    if !unit_dir().join(TIMER_NAME).exists() {
        info("The widget timer is not installed.");
        return Ok(());
    }

    systemctl(&["disable", "--now", TIMER_NAME]).await?;
    for unit in [SERVICE_NAME, TIMER_NAME] {
        let path = unit_dir().join(unit);
        if path.exists() {
            std::fs::remove_file(&path)?;
        }
    }
    systemctl(&["daemon-reload"]).await?;

    ok("The widget timer is removed. The files keep the last status they got.");
    Ok(())
}
