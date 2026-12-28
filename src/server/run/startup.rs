// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Preflight the machine and weights, then start the container. The start
//! runs inside one `start` span carrying the model, so the journal records
//! the start and the end of every server start with the model it names.

use crate::{config::context::heal_context, weights::report_download};
mod launch;

use std::{
    env::var,
    io::{IsTerminal, stdin},
    path::Path
};

use launch::{prepare_container, run_prepared_container, run_registry_model};

use super::connection::print_connection_info;
use crate::{
    cli::{args::server::EngineKnobs, output::info},
    config::Config,
    error::{AppError, AppResult},
    podman::pull_image_if_missing,
    registry::{MAIN_CONTAINER, models::ModelKey, npu::npu_models},
    server::{
        check_npu_weights, check_serve_floor, check_start_preflight, container_exists_async,
        container_running_async, search_down, server_without_checkpoint, spawn_search_when_up,
        status::server_status, stock_resident, stop_model
    },
    system::{check::enforce, machine::detect},
    weights::{
        CHECKPOINT_FILE_HT43, downloader::download_weights, loom_package_dir, quant_download_gib,
        refuse_embedding_package, refuse_package_without_id, selected_checkpoint,
        weights_check_auto, weights_remaining_gib
    }
};

/// Options for running a model.
#[derive(Debug, Clone)]
pub struct RunOptions {
    pub model:  ModelKey,
    pub engine: EngineKnobs
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            model:  ModelKey::Qwen,
            engine: EngineKnobs::default()
        }
    }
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
    download_gib: u64
) -> AppResult<u64> {
    use crate::cli::output::{ask_yes_no, warn};
    if !weights_status.has_errors {
        return Ok(download_gib);
    }
    warn(&format!(
        "Some model files are missing in {}:",
        models_dir.display()
    ));
    weights_status.print_status();
    crate::term_err!();
    crate::term_err!("  A download resumes from what is already on disk.");
    crate::term_err!("  The server fetches a missing model file on start, but it never repairs");
    crate::term_err!("  a file that is on disk and the wrong size.");
    crate::term_err!();
    let actual = weights_remaining_gib(models_dir, vision, checkpoint, None);
    let download_gib = if actual > 0 { actual } else { download_gib };
    if !stdin().is_terminal() {
        warn("This is not a terminal, so the download is not offered.");
        warn(
            "The server fetches a missing model file on start; a corrupt one needs `xenon init`."
        );
        return Ok(download_gib);
    }
    if ask_yes_no(
        &format!("Download or repair the model files now (~{download_gib} GiB)?"),
        true
    )? {
        tracing::info!(gib = download_gib, "the weights download is accepted");
        report_download(
            "model files",
            download_weights(
                models_dir,
                config.halogen_image.as_deref(),
                vision,
                checkpoint,
                None
            )
            .await?
        )?;
    } else {
        warn("The start continues without the download.");
        warn("The server fetches a missing model file on start; a corrupt one will fail.");
    }
    crate::term_err!();
    Ok(download_gib)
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
pub fn check_machine(config: &Config) -> AppResult<()> {
    if var("XENON_SKIP_PREFLIGHT").unwrap_or_default() == "1" {
        return Ok(());
    }
    let weights = config.models_dir.clone();
    let info = detect(weights.as_deref());
    enforce(&info)
}

/// Run a model (main entry point).
///
/// When the configured checkpoint names a Loom program package, the start
/// serves the package instead of the stock weights: the context heal stays
/// out (the package brings its own context and the catalog facts of the
/// model slot do not bound it), the weights checks, download offers, and
/// the stock serve floor are skipped, a package that names no model id
/// stops the start before anything spawns, and an embedding package —
/// which Halogen Flash does not serve — is refused with the setting that
/// answers it.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[tracing::instrument(
    name = "start",
    skip(config, options),
    fields(model = %options.model.as_str())
)]
pub async fn run_model(config: &Config, options: RunOptions) -> AppResult<()> {
    tracing::info!(model = options.model.as_str(), "the server start begins");
    let package_hint = loom_package_dir(config);
    let healed = if package_hint.is_some() {
        None
    } else {
        Some(heal_context(config).await?)
    };
    let config = healed.as_ref().unwrap_or(config);
    config.validate_for_start()?;
    check_machine(config)?;
    check_start_preflight(options.model)?;
    check_npu_weights(config)?;
    if options.model != ModelKey::Qwen {
        return run_registry_model(config, &options);
    }
    let package = loom_package_dir(config);
    if let Some(dir) = &package {
        refuse_package_without_id(config, dir)?;
        refuse_embedding_package(dir)?;
    }
    let kv8_on = package.is_none()
        && (config.resolved_bool("HALOGEN_KV8", "HALOGEN_KV8", false)
            || selected_checkpoint(config) == CHECKPOINT_FILE_HT43
            || options.engine.lowvram);
    let weights = if package.is_none() {
        let models_dir = config.configured_models_dir()?;
        if !models_dir.exists() {
            return Err(AppError::WeightsDirMissing {
                path: models_dir.display().to_string()
            });
        }
        let vision = config.resolved_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
        let checkpoint = selected_checkpoint(config);
        let download_gib = quant_download_gib(&checkpoint);
        let weights_status = weights_check_auto(&models_dir, vision, &checkpoint)?;
        let download_gib = offer_weights_download(
            config,
            &models_dir,
            vision,
            &checkpoint,
            &weights_status,
            download_gib
        )
        .await?;
        Some((weights_status, download_gib))
    } else {
        None
    };
    take_port_from_running_server(config).await?;
    if container_exists_async(MAIN_CONTAINER).await? {
        return Err(AppError::Generic {
            message: format!(
                "A Halogen Flash server named '{MAIN_CONTAINER}' already exists. Run `xenon stop` first."
            )
        });
    }
    if package.is_none()
        && let Some(main) = stock_resident(options.model)
    {
        check_serve_floor(config, main)?;
    }
    let npu_models = npu_models(config);
    let (spec, log_file) = prepare_container(config, kv8_on, npu_models.as_deref())?;
    pull_image_if_missing(
        &spec.image,
        &format!("The server is not here yet; fetching {} ...", spec.image)
    )?;
    print_connection_info(
        config,
        &spec,
        kv8_on,
        npu_models.as_deref(),
        package.as_deref(),
        weights.as_ref()
    );
    info(&format!("The log is in {}", log_file.display()));
    let search_handle = spawn_search_when_up(config, &spec.name);
    if let Err(error) = run_prepared_container(config, &spec, options.engine.log).await {
        search_handle.abort();
        search_down();
        return Err(error);
    }
    drop(search_handle);
    Ok(())
}

/// Take port from running server (stop NPU-only or show status).
///
/// # Arguments
///
/// * `config` — the loaded configuration the status query uses.
///
/// # Errors
///
/// Returns an error when the running server cannot be stopped or queried.
async fn take_port_from_running_server(config: &Config) -> AppResult<()> {
    if !container_running_async(MAIN_CONTAINER).await? {
        return Ok(());
    }
    let alone = tokio::task::spawn_blocking(|| server_without_checkpoint(MAIN_CONTAINER))
        .await
        .map_err(|error| AppError::Generic {
            message: format!("the server state check failed: {error}")
        })?;
    if alone {
        info("The NPU-only server stops; the model needs its port.");
        stop_model(MAIN_CONTAINER)?;
    } else {
        server_status(config).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_run_options_default() {
        let opts = RunOptions::default();
        assert_eq!(opts.model, ModelKey::Qwen);
        assert!(!opts.engine.log);
        assert!(!opts.engine.lowvram);
    }
}
