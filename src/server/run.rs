// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Run a model — preflight, weights check, container start.

use crate::config::Config;
use crate::error::{AppError, AppResult};
use crate::registry::ContainerSpec;
use crate::registry::models::ModelKey;
use crate::server::{
    check_start_preflight, container_exists, container_running, running_model_key,
    server_without_checkpoint, stop_model,
};
use crate::weights::{
    CHECKPOINT_FILE_HT43, quant_download_gib, selected_checkpoint, weights_check_auto,
    weights_remaining_gib,
};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Options for running a model.
#[derive(Debug, Clone)]
pub struct RunOptions {
    pub model: ModelKey,
    pub log: bool,
    pub lowvram: bool,
    pub explicit_model: bool,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            model: ModelKey::Qwen,
            log: false,
            lowvram: false,
            explicit_model: false,
        }
    }
}

/// Handle a start without an explicit model: show the status or free the port.
async fn handle_bare_start(config: &Config, options: &RunOptions) -> AppResult<bool> {
    if options.explicit_model || options.log || options.lowvram {
        return Ok(false);
    }

    let Some(running) = running_model_key()? else {
        return Ok(false);
    };

    if running != ModelKey::Qwen {
        stop_model(running.container_name())?;
        return Ok(false);
    }

    let container = running.container_name();
    if server_without_checkpoint(container) {
        stop_model(container)?;
        return Ok(false);
    }

    let _ = crate::server::status::server_status(config).await;
    Ok(true)
}

/// Offer the download of the weights the disk misses.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
/// * `models_dir` — the folder that holds the weights.
/// * `vision` — whether the vision tower runs.
/// * `checkpoint` — the checkpoint the deployment uses.
/// * `weights_status` — the result of the weights check.
/// * `download_gib` — the size the download takes when the disk misses nothing.
///
/// # Returns
///
/// The size the download takes.
async fn offer_weights_download(
    config: &Config,
    models_dir: &Path,
    vision: bool,
    checkpoint: &str,
    weights_status: &crate::weights::checker::WeightsCheck,
    download_gib: u64,
) -> AppResult<u64> {
    use crate::cli::output::ask_yes_no;

    if !weights_status.has_errors {
        return Ok(download_gib);
    }

    eprintln!("[WARN] Some weights missing in {}:", models_dir.display());
    weights_status.print_status();
    eprintln!();
    eprintln!("  A download resumes from what is already on disk.");
    eprintln!("  The engine's own HALOGEN_DOWNLOAD fetches a MISSING checkpoint on start, but");
    eprintln!("  it never repairs a file that is present and the wrong size.");
    eprintln!();

    let actual = weights_remaining_gib(models_dir, vision, checkpoint, None);
    let download_gib = if actual > 0 { actual } else { download_gib };

    if !atty::is(atty::Stream::Stdin) {
        eprintln!("[WARN] Not a terminal: skipping the download offer.");
        eprintln!("[WARN] A missing checkpoint is fetched by the engine on start;");
        eprintln!("[WARN] a corrupt one needs `hfs setup`.");
        return Ok(download_gib);
    }

    if ask_yes_no(
        &format!("  Download / repair the missing weights now (~{download_gib} GiB)?"),
        true,
    )? {
        crate::weights::downloader::download_weights(
            models_dir,
            config.halogen_image.as_deref(),
            vision,
            checkpoint,
            None,
        )
        .await?;
    } else {
        eprintln!("[WARN] Continuing without downloading.");
        eprintln!("[WARN] The engine fetches a missing checkpoint itself (HALOGEN_DOWNLOAD);");
        eprintln!("[WARN] a corrupt one will fail.");
    }
    eprintln!();

    Ok(download_gib)
}

/// Build the container spec and the log file for a start.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
/// * `options` — the options the start carries.
/// * `kv8_on` — whether the 8-bit KV cache runs.
///
/// # Returns
///
/// The container spec and the log file, when the start logs.
fn prepare_container(
    config: &Config,
    options: &RunOptions,
    kv8_on: bool,
) -> AppResult<(ContainerSpec, Option<PathBuf>)> {
    let npu_models = config.halogen_npu_models.clone().filter(|s| !s.is_empty());
    let npu_device = if npu_models.is_some() {
        crate::registry::npu::npu_device_for_container(config)
    } else {
        None
    };

    let mut spec = ContainerSpec::for_main_model(config, kv8_on, npu_models, npu_device)?;

    let log_file = if options.log {
        let log_dir = log_dir();
        std::fs::create_dir_all(&log_dir)?;
        let log_file = log_dir.join(format!(
            "run-{}.log",
            chrono::Local::now().format("%Y-%m-%d-%H-%M-%S")
        ));
        spec.log_driver = Some("k8s-file".to_string());
        spec.log_path = Some(log_file.clone());
        Some(log_file)
    } else {
        None
    };

    Ok((spec, log_file))
}

/// Check that the machine can run the engine before anything starts.
///
/// The engine is written for Strix Halo, so the machine is read and checked
/// while nothing runs yet. The weights folder is the one the configuration
/// names, so the report names the disk that holds the models.
///
/// # Arguments
///
/// * `config` — the configuration of the machine.
///
/// # Errors
///
/// Returns an error when the machine misses a requirement the engine needs.
fn check_machine(config: &Config) -> AppResult<()> {
    let weights = config.models_dir.clone();
    let info = crate::system::machine::detect(weights.as_deref());
    crate::system::check::enforce(&info)
}

/// Run a model (main entry point).
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn run_model(config: &Config, options: RunOptions) -> AppResult<()> {
    config.validate_for_start()?;
    check_machine(config)?;

    if options.model != ModelKey::Qwen {
        return run_registry_model(config, &options);
    }

    if handle_bare_start(config, &options).await? {
        return Ok(());
    }

    check_start_preflight(options.model)?;

    let models_dir = config
        .models_dir
        .as_ref()
        .ok_or_else(|| AppError::ConfigInvalid {
            path: config
                .source_path
                .as_ref()
                .map_or_default(|p| p.display().to_string()),
            reason: "MODELS_DIR not set".to_string(),
        })?;

    if !models_dir.exists() {
        return Err(AppError::WeightsDirMissing {
            path: models_dir.display().to_string(),
        });
    }

    let kv8_on = config.get_bool("HALOGEN_KV8", "HALOGEN_KV8", false)
        || selected_checkpoint(config) == CHECKPOINT_FILE_HT43
        || options.lowvram;

    let vision = config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
    let checkpoint = selected_checkpoint(config);
    let download_gib = quant_download_gib(&checkpoint);

    let weights_status = weights_check_auto(models_dir, vision, &checkpoint)?;
    let download_gib = offer_weights_download(
        config,
        models_dir,
        vision,
        &checkpoint,
        &weights_status,
        download_gib,
    )
    .await?;

    take_port_from_running_server().await?;

    if container_exists("halogen-flash") {
        return Err(AppError::Generic {
            message: "A container named 'halogen-flash' already exists. Run stop first."
                .to_string(),
        });
    }

    let npu_models_for_report = config.halogen_npu_models.clone().filter(|s| !s.is_empty());
    let (spec, log_file) = prepare_container(config, &options, kv8_on)?;

    pull_image_if_missing(&spec.image)?;

    print_connection_info(
        config,
        &spec,
        kv8_on,
        npu_models_for_report.as_deref(),
        &weights_status,
        download_gib,
    );

    let search_handle = start_search_service_background(&spec.name, config);

    let cmd = spec.to_command();
    let mut child = Command::new(&cmd[0])
        .args(&cmd[1..])
        .stdin(Stdio::null())
        .stdout(if options.log {
            Stdio::piped()
        } else {
            Stdio::inherit()
        })
        .stderr(if options.log {
            Stdio::piped()
        } else {
            Stdio::inherit()
        })
        .spawn()?;

    let child_pid = child.id();
    setup_signal_handlers(child_pid);

    let status = child.wait()?;

    drop(search_handle);

    if let Some(log_file) = log_file {
        eprintln!("[INFO] Log saved: {}", log_file.display());
    }

    if !status.success() {
        return Err(AppError::PodmanError {
            command: "podman run".to_string(),
            message: format!("Container exited with status: {status}"),
        });
    }

    Ok(())
}

/// Run a registry model (inkling, flint).
fn run_registry_model(config: &Config, options: &RunOptions) -> AppResult<()> {
    let registry = crate::registry::models::ModelRegistry::from_key(options.model);
    let container_name = registry.container.clone();

    for key in crate::registry::MODEL_KEYS {
        if container_running(key.container_name()) {
            stop_model(key.container_name())?;
        }
    }

    let _ = Command::new("podman")
        .args(["rm", "-f", &container_name])
        .status();

    let image = registry.image.as_deref().ok_or_else(|| AppError::Generic {
        message: format!("the registry holds no image for {}", options.model.as_str()),
    })?;
    pull_image_if_missing(image)?;

    let spec = ContainerSpec::for_registry_model(options.model, config)?;

    let cmd = spec.to_command();
    let status = Command::new(&cmd[0]).args(&cmd[1..]).status()?;

    if !status.success() {
        return Err(AppError::PodmanError {
            command: "podman run".to_string(),
            message: format!("Container exited with status: {status}"),
        });
    }

    Ok(())
}

/// Pull image if not present.
fn pull_image_if_missing(image: &str) -> AppResult<()> {
    if !image_exists(image)? {
        eprintln!("[INFO] Image not found. Pulling {image} ...");
        let status = Command::new("podman").args(["pull", image]).status()?;
        if !status.success() {
            return Err(AppError::PodmanError {
                command: "podman pull".to_string(),
                message: "Failed to pull image".to_string(),
            });
        }
    }
    Ok(())
}

fn image_exists(image: &str) -> AppResult<bool> {
    let output = Command::new("podman")
        .args(["image", "exists", image])
        .output()?;
    Ok(output.status.success())
}

/// Take port from running server (stop NPU-only or show status).
async fn take_port_from_running_server() -> AppResult<()> {
    if container_running("halogen-flash") {
        if server_without_checkpoint("halogen-flash") {
            eprintln!("[INFO] Stopping NPU-only server — the model needs its port.");
            stop_model("halogen-flash")?;
        } else {
            crate::server::status::server_status(&Config::default()).await?;
        }
    }
    Ok(())
}

/// Print connection info.
fn print_connection_info(
    config: &Config,
    spec: &ContainerSpec,
    kv8_on: bool,
    npu_models: Option<&str>,
    weights_status: &crate::weights::checker::WeightsCheck,
    download_gib: u64,
) {
    let bind_host = config.get_string("BIND_HOST", "BIND_HOST", "127.0.0.1");
    let port = config.get::<u16>("PORT", "PORT", 8731);

    let display_host = if bind_host == "0.0.0.0" {
        get_first_local_ip().unwrap_or_else(|| "0.0.0.0".to_string())
    } else {
        bind_host.clone()
    };

    let image_display = crate::config::images::image_display(&spec.image);

    eprintln!();
    eprintln!("============================================");
    eprintln!(
        " {} Server (halogen-flash)",
        crate::registry::models::ModelLabel::Qwen38FlashNext
    );
    eprintln!("============================================");
    eprintln!();
    eprintln!("  Image:      {image_display}");
    eprintln!(
        "  Weights:    {}",
        config
            .models_dir
            .as_ref()
            .map_or_else(|| "-".to_string(), |p| p.display().to_string())
    );
    eprintln!("  Checkpoint: {}", selected_checkpoint(config));
    eprintln!(
        "  Slots:      {}",
        config.get::<u32>("HALOGEN_KV_SLOTS", "HALOGEN_KV_SLOTS", 4)
    );
    eprintln!(
        "  Vision:     {}",
        if config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false) {
            "on"
        } else {
            "off"
        }
    );
    eprintln!("  KV cache:   {}", if kv8_on { "8-bit" } else { "16-bit" });

    if let Some(models) = npu_models {
        eprintln!("  NPU side:   {models}");
    }

    eprintln!();
    eprintln!("  Endpoint:  http://{display_host}:{port}/v1/chat/completions");
    eprintln!("  Health:    http://{display_host}:{port}/health");

    if let Some(key) = &config.halogen_api_key {
        if !key.is_empty() {
            let masked = crate::cli::output::mask_secret(key);
            eprintln!("  API key:   {masked}");
            eprintln!("  Clients send it as   Authorization: Bearer <key>");
            eprintln!("                   or  x-api-key: <key>");
        }
    } else if bind_host != "127.0.0.1" {
        eprintln!();
        eprintln!(
            "  NOTE: UNAUTHENTICATED. Anyone who can reach {display_host} can use this server."
        );
        eprintln!("  Run refresh to add an API key.");
    }

    eprintln!();
    eprintln!("  Stop:      Ctrl + C");
    eprintln!("             OR run `hfs stop` from another terminal");
    eprintln!();

    if weights_status.has_errors {
        eprintln!(
            "  The weights are not complete: this start downloads them (~{download_gib} GiB,"
        );
        eprintln!("  resumes if interrupted) and then loads them for minutes.");
    }

    eprintln!("============================================");
    eprintln!();
}

fn get_first_local_ip() -> Option<String> {
    let output = std::process::Command::new("hostname")
        .args(["-I"])
        .output()
        .ok()?;
    let ips = String::from_utf8_lossy(&output.stdout);
    ips.split_whitespace()
        .next()
        .map(std::string::ToString::to_string)
}

/// Log directory for start logs.
fn log_dir() -> PathBuf {
    dirs::state_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".local/state"))
        .join("halogen-flash/logs")
}

/// Start search service in background.
fn start_search_service_background(
    container_name: &str,
    config: &Config,
) -> tokio::task::JoinHandle<()> {
    use crate::config::search::{search_configured, start_service};

    if !search_configured(config) {
        return tokio::spawn(async {});
    }

    let config_clone = config.clone();
    let container_name_owned = container_name.to_string();
    tokio::spawn(async move {
        for _ in 0..60 {
            if container_running(&container_name_owned) {
                break;
            }
            tokio::time::sleep(tokio::time::Duration::from_secs(1)).await;
        }

        if container_running(&container_name_owned) {
            let _ = start_service(&config_clone).await;
        }
    })
}

/// Setup signal handlers to forward to container.
fn setup_signal_handlers(pid: u32) {
    use tokio::signal;

    let pid_arc = std::sync::Arc::new(std::sync::Mutex::new(Some(pid)));

    let pid_term = pid_arc.clone();
    tokio::spawn(async move {
        if let Ok(mut stream) = signal::unix::signal(signal::unix::SignalKind::terminate()) {
            stream.recv().await;
        }
        if let Ok(guard) = pid_term.lock()
            && let Some(pid) = *guard
        {
            let _ = std::process::Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .status();
        }
    });

    let pid_int = pid_arc;
    tokio::spawn(async move {
        let _ = signal::ctrl_c().await;
        if let Ok(guard) = pid_int.lock()
            && let Some(pid) = *guard
        {
            let _ = std::process::Command::new("kill")
                .args(["-INT", &pid.to_string()])
                .status();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_run_options_default() {
        let opts = RunOptions::default();
        assert_eq!(opts.model, ModelKey::Qwen);
        assert!(!opts.log);
        assert!(!opts.lowvram);
    }
}
