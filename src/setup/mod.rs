// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Setup flow — interactive onboarding for Halogen Flash on AMD Strix Halo.

pub mod integrations;
pub mod interactive;
pub mod preflight;
pub mod weights;
pub mod writer;

use crate::config::Config;
use crate::error::AppResult;

/// Setup options.
#[derive(Debug, Clone, Default)]
pub struct SetupOptions {
    pub lowvram: bool,
}

/// Run the full setup flow.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn run_setup(config: &mut Config, options: SetupOptions) -> AppResult<()> {
    preflight::run_preflight()?;

    interactive::run_interactive_config(config, options.lowvram)?;

    writer::write_config(config)?;

    if interactive::should_download_weights()? {
        weights::download_weights_step(config, options.lowvram).await?;
    }

    if integrations::install_git_hooks()? {
        use crate::cli::output::info;
        info("Git hooks: linked to this binary");
    }

    if integrations::install_integrations()? {
        use crate::cli::output::info;
        info("Integrations: installed for the tools found on this machine");
    }

    print_setup_complete(config, options.lowvram);

    Ok(())
}

fn print_setup_complete(config: &Config, lowvram: bool) {
    use crate::cli::output::{field, heading, info, scheme};

    heading(scheme(), "Setup — the machine is ready");

    let model_name = if lowvram { "ht43 (low VRAM)" } else { "v2" };
    field("Model", &format!("Qwen3.8-Flash-Next ({model_name})"));
    field(
        "Model files",
        &config
            .models_dir
            .as_ref()
            .map_or_else(|| "not set".to_string(), |p| p.display().to_string()),
    );
    field(
        "Settings",
        &config
            .source_path
            .as_ref()
            .map_or_else(|| "config.env".to_string(), |p| p.display().to_string()),
    );

    if config.halogen_api_key.is_some() {
        field("API key", "set");
    }

    let port = config.port.unwrap_or(8731);
    let bind_host = config.bind_host.as_deref().unwrap_or("127.0.0.1");
    field(
        "Endpoint",
        &format!("http://{bind_host}:{port}/v1/chat/completions"),
    );

    info("Run `hfs model use` to start the model.");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_setup_options_default() {
        let opts = SetupOptions::default();
        assert!(!opts.lowvram);
    }
}
