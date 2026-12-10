// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Model status — what runs, what was used last, the files, the sidecars.

use crate::{
    cli::output::{field, scheme},
    config::Config,
    error::AppResult
};

/// Print the model report.
///
/// The server has its own report, `hfs status`; this one is about the models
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
    let running = crate::server::running_model_key()?;
    let last = crate::server::last_used_model();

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

    let models_dir = crate::registry::model_dir(crate::registry::models::ModelKey::Qwen, config);
    let vision = config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
    if let Ok(Some(freshness)) = crate::weights::weights_fresh(
        &models_dir,
        vision,
        &crate::weights::selected_checkpoint(config)
    ) {
        let line = match freshness.as_str() {
            "current" => {
                colors.colorize("green", "current — the same as the listing on Hugging Face")
            }
            "changed" => colors.colorize(
                "yellow",
                "changed upstream — run `hfs upgrade --models` to repair"
            ),
            other => other.to_string()
        };
        field("Model files", &line);
    }

    let sidecars = crate::server::served_sidecars(config).await?;
    if sidecars.is_empty() {
        field("NPU models", &colors.colorize("yellow", "none served"));
    } else {
        field(
            "NPU models",
            &colors.colorize("green", &sidecars.join(", "))
        );
    }

    let named = crate::registry::npu::npu_models(config);
    if named.is_none_or(|named| named.is_empty()) {
        field(
            "NPU configured",
            &colors.colorize("yellow", "HALOGEN_NPU_MODELS names nothing")
        );
    }

    println!();
    crate::cli::output::hint(
        "Next: load the selected — `hfs model use qwen4-35b`, the table — `hfs model list`"
    );
    Ok(())
}
