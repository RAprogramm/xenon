// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! NPU sidecar management — manifest, check, fetch, probe, host-check/install, autostart.

pub mod autostart;
pub mod check_fetch;
pub mod host;
pub mod manifest;
pub mod probe;

use crate::config::Config;
use crate::error::AppResult;
use crate::registry::npu::{npu_dir, npu_models};

pub use autostart::{autostart_disable, autostart_enable, autostart_status};
pub use check_fetch::{check_npu_models, fetch_npu_models};
pub use host::{host_check, host_install};
pub use manifest::{ManifestCache, load_manifest};
pub use probe::probe_npu_models;

use crate::cli::args::{AutostartAction, NpuCommand};

/// Execute NPU command.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn execute_npu(config: &Config, cmd: NpuCommand) -> AppResult<()> {
    match cmd {
        NpuCommand::Status => npu_status(config).await,
        NpuCommand::List => list_npu_models(config).await,
        NpuCommand::Check { ids } => check_npu_models(config, &ids).await,
        NpuCommand::Update { ids } => fetch_npu_models(config, &ids).await,
        NpuCommand::Probe => probe_npu_models(config).await,
        NpuCommand::HostCheck => host_check().await,
        NpuCommand::HostInstall => host_install().await,
        NpuCommand::Serve => crate::server::npu_serve::serve_npu(config).await,
        NpuCommand::Autostart { action } => match action {
            AutostartAction::On => autostart_enable(config).await,
            AutostartAction::Off => autostart_disable().await,
            AutostartAction::Status => autostart_status(config).await,
        },
    }
}

/// Show NPU status.
async fn npu_status(config: &Config) -> AppResult<()> {
    use crate::cli::output::{field, scheme};
    let colors = scheme();

    let ids = npu_models(config).unwrap_or_default();
    let device = crate::registry::npu::npu_device_for_container(config);

    println!("NPU — the models that run on the accelerator");
    println!();
    field(
        "Device",
        &device.map_or_else(
            || colors.colorize("yellow", "none found"),
            |found| colors.colorize("green", &found),
        ),
    );
    field(
        "Named",
        &if ids.is_empty() {
            colors.colorize("yellow", "HALOGEN_NPU_MODELS names none")
        } else {
            ids.clone()
        },
    );

    let model_ids: Vec<String> = ids.split(',').map(|s| s.trim().to_string()).collect();
    if !model_ids.is_empty() {
        println!();
        println!("  On disk");
        let manifest = load_manifest(config).await?;
        let results = manifest.check_models(&model_ids, &npu_dir());
        for result in results {
            let state = if result.missing == 0 && result.wrong == 0 {
                colors.colorize("green", &result.state)
            } else {
                colors.colorize("yellow", &result.state)
            };
            println!(
                "    {:<28}  {state}  {}/{} files · {:.1} GiB",
                result.id, result.good, result.total, result.size_gib
            );
        }
    }

    let loaded = served_sidecars_list(config).await?;
    println!();
    field(
        "Served now",
        &if loaded.is_empty() {
            colors.colorize("yellow", "the server answers with no NPU model")
        } else {
            loaded.join(", ")
        },
    );

    println!();
    println!("Run `hfs npu host-check` for the gates, `hfs npu probe` for live timings.");

    Ok(())
}

/// List all NPU models from manifest.
async fn list_npu_models(config: &Config) -> AppResult<()> {
    let manifest = load_manifest(config).await?;
    let rows = manifest.list();

    let name_width = rows
        .iter()
        .map(|(id, _, _, _)| id.len())
        .max()
        .unwrap_or(0)
        .max(4);

    println!("NPU models — what the server can serve");
    println!();
    println!("  {:<name_width$}  {:<12}{:>9}", "MODEL", "TASK", "SIZE");
    for (id, task, size_gib, devices) in &rows {
        println!("  {id:<name_width$}  {task:<12}{size_gib:>7.1} GiB{devices}");
    }
    Ok(())
}

/// Get served sidecars from running server.
async fn served_sidecars_list(config: &Config) -> AppResult<Vec<String>> {
    let port = config.get::<u16>("PORT", "PORT", 8731);
    let api_key = config.halogen_api_key.clone().unwrap_or_default();

    if !crate::server::server_answers(port, &api_key).await? {
        return Ok(Vec::new());
    }

    let url = format!("http://127.0.0.1:{port}/v1/models");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()?;

    let mut req = client.get(&url);
    if !api_key.is_empty() {
        req = req.header("Authorization", format!("Bearer {api_key}"));
    }

    let response = req.send().await?;
    if !response.status().is_success() {
        return Ok(Vec::new());
    }

    let json: serde_json::Value = response.json().await?;
    let health_url = format!("http://127.0.0.1:{port}/health");
    let mut health_req = client.get(&health_url);
    if !api_key.is_empty() {
        health_req = health_req.header("Authorization", format!("Bearer {api_key}"));
    }
    let health_response = health_req.send().await.ok();
    let main_model = match health_response {
        Some(r) => r.json::<serde_json::Value>().await.ok().and_then(|j| {
            j.get("model")
                .and_then(|v| v.as_str().map(std::string::ToString::to_string))
        }),
        None => None,
    };

    let mut sidecars = Vec::new();
    if let Some(data) = json.get("data").and_then(|v| v.as_array()) {
        for model in data {
            if let Some(id) = model.get("id").and_then(|v| v.as_str()) {
                let npu_configured = npu_models(config).is_some_and(|s| s.contains(id));
                if main_model.as_deref() != Some(id) || npu_configured {
                    sidecars.push(id.to_string());
                }
            }
        }
    }

    Ok(sidecars)
}

#[cfg(test)]
mod tests {
    use crate::cli::args::NpuCommand;

    #[test]
    fn test_npu_command_parsing() {
        let _ = NpuCommand::Status;
        let _ = NpuCommand::List;
    }
}
