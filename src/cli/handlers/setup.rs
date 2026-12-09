// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The commands that prepare and refresh the machine.

use crate::{config::Config, error::AppResult};

/// Check the machine and report what is missing.
///
/// # Errors
///
/// Returns an error when the machine state cannot be read.
pub fn init(config: &Config) -> AppResult<()> {
    use crate::cli::output::{heading, info, ok, scheme, warn};

    let colors = scheme();

    let machine = crate::system::machine::detect(config.models_dir.as_deref());
    let check = crate::system::check::check(&machine);

    heading(colors, "Halogen Flash — the machine");
    println!();
    crate::system::report::print_machine(&machine, colors);
    println!();
    crate::system::report::print_requirements(&check, colors);
    println!();
    heading(colors, "Setup");

    for tool in ["podman", "curl"] {
        if crate::cli::output::have(tool) {
            ok(&format!("{tool} is on the path"));
        } else {
            warn(&format!("{tool} is not on the path — install it"));
        }
    }

    let local = std::path::PathBuf::from("config.env");
    let fallback = crate::config::config_fallback_path();
    if local.exists() || fallback.exists() {
        ok("The settings are in place");
    } else {
        warn("There are no settings yet — run `hfs setup`");
    }

    let qwen_dir = crate::registry::model_dir(crate::registry::models::ModelKey::Qwen, config);
    if qwen_dir.exists() {
        ok(&format!("Qwen3.8-Flash-Next is in {}", qwen_dir.display()));
    } else {
        warn("Qwen3.8-Flash-Next is not here yet");
    }

    if crate::server::server_running() {
        ok("Halogen Flash runs");
        println!();
        info("Run `hfs` to see the full status.");
    } else {
        info("Halogen Flash does not run");
        println!();
        info("Run `hfs model use` to start the last-used model.");
        info("Run `hfs model list` to choose a model.");
    }

    if crate::server::setup_running() {
        println!();
        warn("The setup runs in the background right now.");
    }

    Ok(())
}

/// Run the interactive setup.
///
/// # Errors
///
/// Returns an error when the setup cannot complete.
pub async fn setup(config: &mut Config, lowvram: bool) -> AppResult<()> {
    let options = crate::setup::SetupOptions {
        lowvram
    };
    crate::setup::run_setup(config, options).await
}

/// Refresh the images, the weights, and the configuration.
///
/// # Errors
///
/// Returns an error when the refresh cannot complete.
pub async fn refresh(
    config: &mut Config,
    image_override: Option<String>,
    verify: bool
) -> AppResult<()> {
    let options = crate::refresh::RefreshOptions {
        image_override,
        verify
    };
    crate::refresh::run_refresh(config, options).await
}
