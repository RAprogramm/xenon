// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The NPU scope of an upgrade: fetch the missing sidecar models.

use crate::{
    cli::output::{info, ok, warn},
    config::Config,
    error::AppResult,
};

/// Fetch the NPU models the configuration names and the disk misses.
///
/// # Arguments
///
/// * `config` — the loaded configuration; `HALOGEN_NPU_MODELS` names them.
/// * `yes` — fetch without the questions.
///
/// # Errors
///
/// Returns an error when the fetch fails.
pub async fn upgrade_npu(config: &Config, yes: bool) -> AppResult<()> {
    let Some(ids) = crate::registry::npu::npu_models(config) else {
        warn("The configuration names no NPU models. Name them in HALOGEN_NPU_MODELS first.");
        return Ok(());
    };

    if !yes {
        info(&format!("Fetching the NPU models: {ids}"));
    }

    let id_list: Vec<String> = ids.split(',').map(str::trim).map(String::from).collect();
    crate::npu::fetch_npu_models(config, &id_list).await?;
    ok("The NPU models are in place.");
    Ok(())
}
