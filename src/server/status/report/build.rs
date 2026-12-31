// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The report the CLI prints: the check that runs, the warnings it collects,
//! and the file whose absence means the machine is not set up.

use super::sections::{CliReport, MachineReport, StatusReport, model_reports};
use crate::{
    cli::report::{SCHEMA_VERSION, Warning, WarningCode},
    config::{Config, source_path},
    error::{AppError, AppResult},
    install::{installed_path, staleness},
    registry::upstream::EngineUpdate,
    server::status::{StatusOutput, server_status},
    system::{
        check::{MachineCheck, State},
        report::detect_and_check
    }
};

/// Collect the warnings the status carries.
///
/// # Arguments
///
/// * `status` — the server status the warnings come from.
/// * `check` — the machine requirements the warnings name.
/// * `staleness` — why the CLI binary is outdated, when it is.
#[must_use]
pub fn collect_warnings(
    status: &StatusOutput,
    check: &MachineCheck,
    staleness: Option<&str>
) -> Vec<Warning> {
    let mut warnings = Vec::new();
    if let Some(reason) = staleness {
        warnings.push(Warning::new(
            WarningCode::BinaryOutdated,
            format!("The CLI binary is outdated — {reason}"),
            Some("xenon upgrade --cli".to_string())
        ));
    }
    if let Some(EngineUpdate::Available(hint)) = &status.update_hint {
        warnings.push(Warning::new(
            WarningCode::EngineUpdateAvailable,
            hint.clone(),
            Some("xenon upgrade --engine".to_string())
        ));
    }
    if let Some(percent) = status.kv_percent()
        && percent >= 90
    {
        warnings.push(Warning::new(
            WarningCode::KvCacheHigh,
            format!("The KV cache is {percent}% full — restart the model to clear it: `xenon model restart`"),
            Some("xenon model restart".to_string())
        ));
    }
    if let (Some(running), Some(selected)) = (status.model, status.last_used)
        && running != selected
    {
        warnings.push(Warning::new(
            WarningCode::ModelMismatch,
            format!("The server runs {running} — {selected} is selected"),
            Some(format!("xenon model use {selected}"))
        ));
    }
    if status.container_state_drift {
        warnings.push(Warning::new(
            WarningCode::ContainerStateDrift,
            "Podman reports the server stopped, but Halogen answers on the port".to_string(),
            None
        ));
    }
    for requirement in &check.requirements {
        if requirement.state != State::Met {
            warnings.push(Warning::new(
                WarningCode::RequirementUnmet,
                format!("{} — {}", requirement.name, requirement.found),
                requirement.fix.clone()
            ));
        }
    }
    warnings
}

/// Build the JSON status report from the machine and the server.
///
/// # Errors
///
/// Returns an error when the server status cannot be read.
pub async fn build_status_report(config: &Config) -> AppResult<StatusReport> {
    let models_dir = config.models_dir.clone();
    let (machine, check) =
        tokio::task::spawn_blocking(move || detect_and_check(models_dir.as_deref()))
            .await
            .map_err(|error| AppError::Generic {
                message: format!("the machine check failed: {error}")
            })?;
    let status = server_status(config).await?;
    let staleness = staleness();
    let warnings = collect_warnings(&status, &check, staleness.as_deref());
    let status_for_reports = status.clone();
    let models = tokio::task::spawn_blocking(move || model_reports(&status_for_reports))
        .await
        .map_err(|error| AppError::Generic {
            message: format!("the model reports failed: {error}")
        })?;
    Ok(StatusReport {
        schema_version: SCHEMA_VERSION,
        cli: CliReport {
            version:      env!("CARGO_PKG_VERSION"),
            install_path: installed_path().display().to_string(),
            up_to_date:   staleness.is_none()
        },
        machine: MachineReport::new(&machine, &check),
        server: status.to_server_report(),
        models,
        warnings
    })
}

/// Whether the machine carries a configuration.
///
/// The file the settings are read from names the machine's own file, the one
/// a checkout keeps in its folder, or the one named outright.
pub fn config_exists() -> bool {
    source_path().is_file()
}
