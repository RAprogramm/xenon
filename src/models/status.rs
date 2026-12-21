// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Model status — what runs, what was used last, the files, the sidecars.

use crate::{
    cli::output::{field, hint, scheme},
    config::Config,
    error::AppResult,
    registry::{model_dir, npu::npu_models},
    server::{last_used_model, resident_sidecars, running_model_key},
    weights::freshness_for
};

/// Print the model report.
///
/// The server has its own report, `xenon status`; this one is about the models
/// only: the one that runs, the one used last, the state of the files, the
/// NPU sidecars.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
///
/// # Errors
///
/// Returns an error when the model state cannot be read.
pub async fn show(config: &Config) -> AppResult<()> {
    let colors = scheme();
    let running = running_model_key()?;
    let last = last_used_model();
    println!(
        "{}",
        colors.colorize("bold", "Models — what the server serves")
    );
    field(
        "Running",
        &running.map_or_else(
            || "none — the server runs without a model or is down".to_string(),
            |key| format!("{key} — {}", key.label())
        )
    );
    field(
        "Last used",
        &last.map_or_else(|| "none".to_string(), |key| key.to_string())
    );
    let measured_model = running.unwrap_or(crate::registry::models::ModelKey::Qwen);
    let models_dir = model_dir(measured_model, config);
    let freshness = {
        let _spin = crate::cli::spinner::Spinner::start("Reading the model files state...");
        freshness_for(config, measured_model, &models_dir)
    };
    if let Ok(Some(freshness)) = freshness {
        let line = match freshness.as_str() {
            "current" => {
                colors.colorize("green", "current — the same as the listing on Hugging Face")
            }
            "changed" => colors.colorize(
                "yellow",
                "changed upstream — run `xenon upgrade --models` to repair"
            ),
            other => other.to_string()
        };
        field("Model files", &line);
    }
    let sidecars = {
        let _spin = crate::cli::spinner::Spinner::start("Reading the resident models...");
        resident_sidecars(config).await?
    };
    if sidecars.is_empty() {
        field(
            "NPU models",
            &colors.colorize("yellow", "none resident — they load on first use")
        );
    } else {
        field(
            "NPU models",
            &colors.colorize("green", &sidecars.join(", "))
        );
    }
    let named = npu_models(config);
    if named.is_none_or(|named| named.is_empty()) {
        field(
            "NPU configured",
            &colors.colorize("yellow", "HALOGEN_NPU_MODELS names nothing")
        );
    }
    println!();
    hint("Next: load the selected — `xenon model use <model>`, the table — `xenon model list`");
    Ok(())
}
