// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Start the server without a model — empty or with the NPU sidecars.

use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant}
};

use crate::{
    cli::output::{hint, info},
    config::{Config, context::heal_context},
    error::{AppError, AppResult},
    notify::notify,
    npu::manifest::load_manifest_sync,
    podman::{container_rm, pull_image_if_missing, stderr_detail},
    registry::{
        ContainerSpec, MAIN_CONTAINER,
        container::NpuMount,
        npu::{host_memory_gib, npu_device_for_container, npu_dir, npu_models}
    },
    server::{
        container_exists_async, container_running_async, container_running_checked, log_dir,
        new_log_file, read_stderr_tail, record_launcher_stderr, run::check_machine, search_down,
        server_without_checkpoint, spawn_search_when_up, trim_run_logs
    }
};

/// Report what holds the port a checkpointless server needs.
///
/// # Returns
///
/// `true` when a checkpointless server already serves the port and must be
/// left alone.
///
/// # Errors
///
/// Returns an error when a full model holds the port.
async fn ensure_port_free(config: &Config) -> AppResult<bool> {
    let port = config.server_port();
    if container_running_async(MAIN_CONTAINER).await? {
        if server_without_checkpoint(MAIN_CONTAINER) {
            info("The server already runs without a model. Run `xenon status` to see it.");
            return Ok(true);
        }
        return Err(AppError::Generic {
            message: format!("A full model runs and holds port {port}. Run `xenon stop` first.")
        });
    }
    for key in crate::registry::MODEL_KEYS {
        let container = key.container_name();
        if container != MAIN_CONTAINER && container_running_async(container).await? {
            return Err(AppError::Generic {
                message: format!(
                    "The {} model already holds port {port}. Run `xenon stop` first.",
                    key.display_label()
                )
            });
        }
    }
    Ok(false)
}

/// Check the NPU side the start needs: device, manifest, host memory.
///
/// # Errors
///
/// Returns an error when the device is missing, the manifest cannot be read,
/// or the host memory does not fit the pinned models.
fn prepare_npu(config: &Config, ids: &str) -> AppResult<NpuMount> {
    let device = npu_device_for_container(config).ok_or_else(|| AppError::NpuDeviceMissing {
        device: "/dev/accel/accel0".to_string()
    })?;
    let manifest = load_manifest_sync(config)?;
    let model_ids: Vec<String> = ids.split(',').map(|s| s.trim().to_string()).collect();
    let pinned_gib = manifest.total_pinned_gib(&model_ids, &npu_dir());
    let free_gib = host_memory_gib().unwrap_or(0);
    if free_gib > 0 && free_gib < pinned_gib + 8 {
        return Err(AppError::InsufficientResources {
            resource: "host memory".to_string(),
            have:     free_gib,
            need:     pinned_gib + 8
        });
    }
    Ok(NpuMount {
        ids: ids.to_string(),
        device,
        dir: npu_dir()
    })
}

/// Start the server without a big checkpoint.
///
/// With NPU model ids the small sidecars come up on the NPU; without them the
/// server answers alone, and a model moves in later with `xenon model use`.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn serve(config: &Config, npu_ids: Option<String>) -> AppResult<()> {
    let healed = heal_context(config).await?;
    let config = &healed;
    let npu = match npu_ids.as_deref() {
        Some(ids) => Some(prepare_npu(config, ids)?),
        None => None
    };
    if ensure_port_free(config).await? {
        return Ok(());
    }
    let image = config.configured_image()?;
    search_down();
    if container_exists_async(MAIN_CONTAINER).await?
        && let Err(e) = container_rm(MAIN_CONTAINER)
    {
        crate::term_err!("warning: failed to remove container {MAIN_CONTAINER}: {e}");
        tracing::warn!(
            target: crate::cli::output::JOURNAL_TARGET,
            kind = crate::cli::output::KIND_WARN,
            container = MAIN_CONTAINER,
            error = %e,
            "the container could not be removed before the start"
        );
    }
    let log_file = new_log_file(if npu.is_some() { "serve" } else { "start" })?;
    trim_run_logs(&log_dir())?;
    if npu.is_some() {
        info("Starting the server with the NPU models only — the big model stays on disk.");
    } else {
        info("Starting the server without a model. Load one later: `xenon model use <model>`.");
    }
    info(&format!(
        "Everything Halogen Flash prints: {}",
        log_file.display()
    ));
    let spec = ContainerSpec::for_checkpointless(config, npu.as_ref(), log_file.clone())?;
    let tag = image.split(':').next_back().unwrap_or(&image);
    pull_image_if_missing(&image, &format!("Downloading Halogen Flash {tag}..."))?;
    spec.prepare_mounts()?;
    spec.prepare_secrets(config)?;
    let cmd = spec.to_command();
    let mut stderr_file = tempfile::tempfile()?;
    let mut child = Command::new(&cmd[0])
        .args(&cmd[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(stderr_file.try_clone()?))
        .spawn()?;
    let status = child.wait()?;
    if !status.success() {
        let stderr = read_stderr_tail(&mut stderr_file)?;
        record_launcher_stderr(&log_file, &stderr);
        return Err(AppError::Generic {
            message: format!(
                "The server did not start.\n{}Look: {}",
                stderr_detail(&stderr),
                log_file.display()
            )
        });
    }
    let search = spawn_search_when_up(config, MAIN_CONTAINER);
    finish_when_ready(config, npu.as_ref(), log_file, search).await
}

/// Wait for the started server and report the served state.
///
/// # Arguments
///
/// * `config` — the loaded configuration the port and the key come from.
/// * `npu` — the NPU mount, when the server serves the NPU models.
/// * `log_file` — the log file the start named.
/// * `search` — the task that starts the search service once the port lives.
///
/// # Errors
///
/// Returns an error when the server does not answer in time.
async fn finish_when_ready(
    config: &Config,
    npu: Option<&NpuMount>,
    log_file: PathBuf,
    search: tokio::task::JoinHandle<()>
) -> AppResult<()> {
    let port = config.server_port();
    let api_key = config.api_key_or_empty();
    let timeout = super::ready_timeout();
    let started = Instant::now();
    let alive = || {
        started.elapsed() < Duration::from_secs(3)
            || container_running_checked(MAIN_CONTAINER).unwrap_or(true)
    };
    let wait = if let Some(mount) = npu {
        let wanted: Vec<String> = mount
            .ids
            .split(',')
            .map(str::trim)
            .map(str::to_string)
            .collect();
        super::wait_until_npu_answers(port, &api_key, timeout, &wanted, alive).await
    } else {
        super::wait_until_serves(port, &api_key, timeout, alive).await
    };
    match wait {
        Ok(super::WaitEnded::Answered) => {
            let _ = search.await;
            if let Some(mount) = npu {
                info(&format!("Served: {}", mount.ids));
                notify("Xenon", &format!("Served: {}", mount.ids));
            } else {
                info("Served: the server without a model.");
                notify("Xenon", "Served: the server without a model.");
                hint("Next: load a model — `xenon model use <model>`");
            }
            Ok(())
        }
        Ok(super::WaitEnded::StarterStopped) => {
            search.abort();
            super::search_down();
            wait_for_log_flush().await;
            Err(stopped_error(&log_file))
        }
        Ok(super::WaitEnded::TimedOut) => {
            search.abort();
            super::search_down();
            Err(timeout_error(timeout, &log_file))
        }
        Err(error) => {
            search.abort();
            super::search_down();
            Err(error)
        }
    }
}

/// The refusal a start ends with when the server stays silent.
fn timeout_error(timeout: Duration, log_file: &Path) -> AppError {
    AppError::Generic {
        message: format!(
            "The server did not answer within {}s.\nLook: {}",
            timeout.as_secs(),
            log_file.display()
        )
    }
}

/// Give podman time to flush the stopped container's log to disk.
async fn wait_for_log_flush() {
    for _ in 0..10 {
        if !container_exists_async(MAIN_CONTAINER)
            .await
            .unwrap_or(false)
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

/// The refusal a start ends with when the server exits before answering.
fn stopped_error(log_file: &Path) -> AppError {
    AppError::Generic {
        message: format!(
            "The server stopped while starting.\n{}Look: {}",
            failure_lines(log_file),
            log_file.display()
        )
    }
}

/// The last meaningful lines the server wrote into its log.
fn failure_lines(log_file: &Path) -> String {
    let Ok(mut file) = std::fs::File::open(log_file) else {
        return String::new();
    };
    let Ok(tail) = read_stderr_tail(&mut file) else {
        return String::new();
    };
    tail.lines()
        .rev()
        .filter_map(|line| {
            let body = line.split_once(" stderr F ").map_or(line, |(_, body)| body);
            let body = body.trim();
            (!body.is_empty()).then(|| format!("{}\n", body.chars().take(200).collect::<String>()))
        })
        .take(5)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect()
}

/// Serve the NPU models the configuration names — no big checkpoint.
///
/// # Errors
///
/// Returns an error when the configuration names no NPU models.
pub async fn serve_npu(config: &Config) -> AppResult<()> {
    let ids = npu_models(config).ok_or_else(|| AppError::Generic {
        message: "config.env names no NPU models. Name them in HALOGEN_NPU_MODELS first."
            .to_string()
    })?;
    serve(config, Some(ids)).await
}

/// Start the server without a big model.
///
/// The NPU models the configuration names still serve — they are a
/// standalone models, and a container that names them without the device is
/// refused by the engine.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn start_server_only(config: &Config) -> AppResult<()> {
    config.validate_for_start()?;
    check_machine(config)?;
    match npu_models(config) {
        Some(ids) => serve(config, Some(ids)).await,
        None => serve(config, None).await
    }
}

#[cfg(test)]
mod tests {
    use std::{io::Write, path::Path};

    use super::{failure_lines, stopped_error};

    #[test]
    fn the_failure_report_shows_the_last_server_words() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        writeln!(
            file,
            "2026-12-25T15:58:31.000+07:00 stderr F halogen: oom_score_adj 200 -> 500"
        )
        .unwrap();
        writeln!(
            file,
            "2026-12-25T15:58:31.355+07:00 stderr F halogen: HALOGEN_CTX=1048576 is past the native 262144. Set HALOGEN_ROPE_YARN or lower HALOGEN_CTX."
        )
        .unwrap();
        file.flush().unwrap();
        let report = stopped_error(file.path()).to_string();
        assert!(report.contains("The server stopped while starting."));
        assert!(report.contains("HALOGEN_CTX=1048576"));
        assert!(report.contains(&file.path().display().to_string()));
        assert_eq!(failure_lines(file.path()).lines().count(), 2);
    }

    #[test]
    fn an_empty_or_missing_log_leaves_no_detail() {
        assert_eq!(failure_lines(Path::new("/nonexistent/xenon/log")), "");
        let file = tempfile::NamedTempFile::new().unwrap();
        assert_eq!(failure_lines(file.path()), "");
    }
}
