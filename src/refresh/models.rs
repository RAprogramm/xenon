// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The models scope of an upgrade: the watched accounts, the quant switch,
//! the recheck of everything on disk against Hugging Face.

use crate::{
    cli::output::{hint, ok, warn},
    config::Config,
    error::AppResult,
    registry::local::discover
};

/// Upgrade the model files: the accounts watched, the quant choice, then the
/// recheck of everything on disk against Hugging Face.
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
    discover_watched(config).await;
    if !yes {
        super::quant_switch::prompt_quant_switch(config, image).await?;
    }
    super::weights_recheck::recheck_weights(config, yes).await?;
    super::weights_recheck::recheck_installed_models(config, yes).await?;
    ok("The model files are in place.");
    Ok(())
}

/// Read the watched accounts and say what joined the catalog.
///
/// A machine that cannot reach Hugging Face keeps the catalog it holds: the
/// upgrade goes on and the reason is named.
async fn discover_watched(config: &Config) {
    match discover(config).await {
        Ok(0) => {}
        Ok(count) => {
            let joined = if count == 1 { "model" } else { "models" };
            ok(&format!(
                "{count} new {joined} joined the catalog from the watched authors."
            ));
            hint("See them: `xenon model list`.");
        }
        Err(error) => warn(&format!(
            "The watched authors could not be read: {error} — the catalog keeps what it holds."
        ))
    }
}
