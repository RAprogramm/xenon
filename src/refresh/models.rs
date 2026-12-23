// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The models scope of an upgrade: quant switch, weights recheck.

use crate::{cli::output::ok, config::Config, error::AppResult};

/// Upgrade the model files: the quant choice, then the recheck of everything
/// on disk against Hugging Face.
///
/// Every installed model is visited: the main model through the checkpoint
/// recheck, the catalog models against the files their entry lists. An
/// upgrade without flags leaves nothing stale behind.
///
/// # Arguments
///
/// * `config` — the loaded configuration; the quant switch may rewrite it.
/// * `image` — the image the engine runs, the quant support depends on it.
/// * `yes` — apply without the questions.
///
/// # Errors
///
/// Returns an error when the recheck or the download fails.
pub async fn upgrade_models(config: &mut Config, image: &str, yes: bool) -> AppResult<()> {
    if !yes {
        super::quant_switch::prompt_quant_switch(config, image).await?;
    }
    super::weights_recheck::recheck_weights(config, yes).await?;
    super::weights_recheck::recheck_installed_models(config, yes).await?;
    ok("The model files are in place.");
    Ok(())
}
