// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Model status data: what runs, what was used last, the files, the sidecars.

use crate::{
    config::Config,
    error::AppResult,
    registry::{model_dir, npu::npu_models},
    server::{last_used_model, resident_sidecars, running_model_key_async},
    weights::freshness_for
};

/// The model state the machine reports.
#[derive(Debug)]
pub struct ModelStatus {
    /// The running model key, when one runs.
    pub running:   Option<crate::registry::models::ModelKey>,
    /// The last model the machine used.
    pub last_used: Option<crate::registry::models::ModelKey>,
    /// Freshness of the model files.
    pub freshness: Option<String>,
    /// The NPU sidecars resident now.
    pub sidecars:  Vec<String>,
    /// Whether NPU models are named in config.
    pub npu_named: bool
}

/// Collect the model report.
///
/// # Errors
///
/// Returns an error when the model state cannot be read.
pub async fn collect(config: &Config) -> AppResult<ModelStatus> {
    let running = running_model_key_async().await?;
    let last_used = last_used_model();
    let measured_model = running.unwrap_or(crate::registry::models::ModelKey::Qwen);
    let models_dir = model_dir(measured_model, config);
    let freshness = {
        let _spin = crate::cli::spinner::Spinner::start("Reading the model files state...");
        freshness_for(config, measured_model, &models_dir)
    }?;
    let sidecars = {
        let _spin = crate::cli::spinner::Spinner::start("Reading the resident models...");
        resident_sidecars(config).await?
    };
    let named = npu_models(config);
    Ok(ModelStatus {
        running,
        last_used,
        freshness,
        sidecars,
        npu_named: named.is_some_and(|named| !named.is_empty())
    })
}
