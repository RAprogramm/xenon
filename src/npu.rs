// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! NPU sidecar management — manifest, check, fetch, probe, host-check/install,
//! stop, autostart.

use crate::server::{npu_serve::serve_npu, resident_sidecars, server_answers};
pub mod autostart;
pub mod check_fetch;
pub mod host;
pub mod manifest;
pub mod probe;
pub mod stop;

pub use autostart::{autostart_disable, autostart_enable, autostart_status};
pub use check_fetch::{check_npu_models, fetch_npu_models};
pub use host::{host_check, host_install};
pub use manifest::load_manifest;
pub use probe::probe_npu_models;
pub use stop::stop_model;

use crate::{
    cli::args::{AutostartAction, NpuCommand},
    config::Config,
    error::AppResult,
    registry::npu::{npu_dir, npu_models}
};

/// The model ids `HALOGEN_NPU_MODELS` names, trimmed and without blanks.
#[must_use]
pub fn configured_npu_ids(config: &Config) -> Vec<String> {
    npu_models(config)
        .unwrap_or_default()
        .split(',')
        .map(|entry| entry.trim().to_string())
        .filter(|entry| !entry.is_empty())
        .collect()
}

/// Read the NPU manifest, then check the named models on disk, every model
/// checked at once on its own blocking task.
///
/// # Errors
///
/// Returns an error when the manifest cannot be read.
pub(crate) async fn checked_on_disk(
    config: &Config,
    ids: &[String]
) -> AppResult<Vec<crate::registry::npu::ModelCheckResult>> {
    let spin = crate::cli::spinner::Spinner::start("Reading the NPU manifest...");
    let manifest = load_manifest(config).await?;
    spin.stage("Checking the files on disk...");
    let results = checked_in_parallel(manifest, ids, npu_dir(), &spin).await;
    Ok(results.into_iter().flatten().collect())
}

/// Check the named models against the manifest, every check on its own
/// blocking task, and step the guard forward as each check lands. The
/// results keep the order of the ids; a name the manifest does not carry
/// stays `None`.
pub(crate) async fn checked_in_parallel(
    manifest: crate::registry::npu::NpuManifest,
    ids: &[String],
    npu_dir: std::path::PathBuf,
    spin: &crate::cli::spinner::Spinner
) -> Vec<Option<crate::registry::npu::ModelCheckResult>> {
    let manifest = std::sync::Arc::new(manifest);
    let mut set = tokio::task::JoinSet::new();
    for (index, id) in ids.iter().enumerate() {
        let manifest = std::sync::Arc::clone(&manifest);
        let id = id.clone();
        let dir = npu_dir.clone();
        set.spawn_blocking(move || {
            let result = manifest.check_model(&id, &dir);
            (index, result)
        });
    }
    let mut placed: Vec<Option<crate::registry::npu::ModelCheckResult>> =
        (0..ids.len()).map(|_| None).collect();
    while let Some(joined) = set.join_next().await {
        if let Ok((index, result)) = joined {
            placed[index] = result;
            spin.advance();
        }
    }
    placed
}

/// Print one line per checked model: its state, its files, its size.
///
/// # Arguments
///
/// * `results` — the check results, in the order they were asked for.
/// * `colors` — the palette the state is colored with.
/// * `indent` — the spaces before the model name.
pub(crate) fn print_model_check_results(
    results: &[crate::registry::npu::ModelCheckResult],
    colors: &crate::cli::output::ColorScheme,
    indent: usize
) {
    for result in results {
        let state = if result.missing == 0 && result.wrong == 0 {
            colors.colorize("green", &result.state)
        } else {
            colors.colorize("yellow", &result.state)
        };
        println!(
            "{pad:<width$}  {id:<26}  {state}  {good}/{total} files · {gib:.1} GiB",
            pad = "",
            id = result.id,
            good = result.good,
            total = result.total,
            gib = result.size_gib,
            width = indent
        );
    }
}

/// Execute NPU command.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn execute_npu(config: &Config, cmd: NpuCommand) -> AppResult<()> {
    match cmd {
        NpuCommand::Status => npu_status(config).await,
        NpuCommand::List => list_npu_models(config).await,
        NpuCommand::Check {
            ids
        } => check_npu_models(config, &ids).await,
        NpuCommand::Update {
            ids
        } => fetch_npu_models(config, &ids).await,
        NpuCommand::Probe => probe_npu_models(config).await,
        NpuCommand::HostCheck => host_check(config).await,
        NpuCommand::HostInstall => host_install().await,
        NpuCommand::Serve => serve_npu(config).await,
        NpuCommand::Stop {
            model
        } => stop_model(config, &model).await,
        NpuCommand::Autostart {
            action
        } => match action {
            AutostartAction::On => autostart_enable(config).await,
            AutostartAction::Off => autostart_disable().await,
            AutostartAction::Status => autostart_status(config).await
        }
    }
}

/// Show NPU status.
async fn npu_status(config: &Config) -> AppResult<()> {
    use crate::cli::output::{field, scheme};
    let colors = scheme();
    let model_ids = configured_npu_ids(config);
    let device = crate::registry::npu::NpuDevice::resolve();
    println!("NPU — the models that run on the accelerator");
    println!();
    field(
        "Device",
        &match (&device, model_ids.is_empty()) {
            (Some(found), _) => colors.colorize("green", &found.path.to_string_lossy()),
            (None, true) => colors.colorize(
                "dim",
                "none on the machine, and HALOGEN_NPU_MODELS names none"
            ),
            (None, false) => colors.colorize(
                "yellow",
                "none found — `xenon model npu host-check` shows the gates that block it"
            )
        }
    );
    field(
        "Named",
        &if model_ids.is_empty() {
            colors.colorize("yellow", "HALOGEN_NPU_MODELS names none")
        } else {
            model_ids.join(", ")
        }
    );
    if !model_ids.is_empty() {
        println!();
        println!("  On disk");
        let results = checked_on_disk(config, &model_ids).await?;
        print_model_check_results(&results, colors, 2);
    }
    let serving = {
        let _spin = crate::cli::spinner::Spinner::start("Reading the resident models...");
        npu_serving(config, model_ids.is_empty()).await?
    };
    println!();
    field("Resident now", &serving);
    println!();
    println!(
        "Run `xenon model npu host-check` for the gates, `xenon model npu probe` for live timings."
    );
    Ok(())
}

/// Report which NPU models the running server holds.
///
/// # Arguments
///
/// * `config` — the loaded configuration the port and the key come from.
/// * `none_named` — whether `HALOGEN_NPU_MODELS` names no model.
///
/// # Errors
///
/// Returns an error when the server probe fails.
async fn npu_serving(config: &Config, none_named: bool) -> AppResult<String> {
    use crate::cli::output::scheme;
    let colors = scheme();
    let port = config.server_port();
    let api_key = config.api_key_or_empty();
    if server_answers(port, &api_key).await? {
        match resident_sidecars(config).await? {
            loaded if loaded.is_empty() && none_named => {
                Ok(colors.colorize("yellow", "the server answers with no NPU model"))
            }
            loaded if loaded.is_empty() => {
                Ok(colors.colorize("yellow", "none resident yet — they load on first use"))
            }
            loaded => Ok(loaded.join(", "))
        }
    } else {
        Ok(colors.colorize("yellow", "the server is not running"))
    }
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
    println!(
        "  {model:<name_width$}  {task:<12}{size:>9}",
        model = "MODEL",
        task = "TASK",
        size = "SIZE"
    );
    for (id, task, size_gib, devices) in &rows {
        println!("  {id:<name_width$}  {task:<12}{size_gib:>7.1} GiB{devices}");
    }
    Ok(())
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
