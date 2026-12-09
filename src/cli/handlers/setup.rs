// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The commands that prepare and refresh the machine.

use crate::config::Config;
use crate::error::AppResult;

/// Check the machine and report what is missing.
///
/// # Errors
///
/// Returns an error when the machine state cannot be read.
pub fn init(config: &Config) -> AppResult<()> {
    let colors = crate::cli::output::init_colors();
    let green = |text: &str| colors.colorize("green", text);
    let yellow = |text: &str| colors.colorize("yellow", text);
    let red = |text: &str| colors.colorize("red", text);
    let dim = |text: &str| colors.colorize("dim", text);

    let info = crate::system::machine::detect(config.models_dir.as_deref());
    let check = crate::system::check::check(&info);

    println!("Halogen Flash — setup check");
    println!();
    crate::system::report::print_machine(&info, &colors);
    println!();
    crate::system::report::print_requirements(&check, &colors);
    println!();
    println!("Setup");

    for tool in ["podman", "curl"] {
        if crate::cli::output::have(tool) {
            println!("  {} {}", green("✓"), tool);
        } else {
            println!("  {} {} — {}", red("✗"), tool, yellow("install required"));
        }
    }

    let local = std::path::PathBuf::from("config.env");
    let fallback = crate::config::config_fallback_path();
    if local.exists() || fallback.exists() {
        println!("  {} config.env", green("✓"));
    } else {
        println!("  {} config.env — {}", yellow("⚠"), dim("run `hfs setup`"));
    }

    let qwen_dir = crate::registry::model_dir(crate::registry::models::ModelKey::Qwen, config);
    if qwen_dir.exists() {
        println!(
            "  {} Qwen3.8-Flash-Next installed at {}",
            green("✓"),
            qwen_dir.display()
        );
    } else {
        println!("  {} Qwen3.8-Flash-Next not installed", yellow("⚠"));
    }

    if crate::server::server_running() {
        println!("  {} Server running", green("✓"));
        println!();
        println!("Run `hfs` to see full status.");
    } else {
        println!("  {} Server not running", dim("○"));
        println!();
        println!("Run `hfs use` to start the last-used model.");
        println!("Run `hfs model list` to choose a model.");
    }

    if crate::server::setup_running() {
        println!();
        println!("{} Setup is currently running in background.", yellow("⚠"));
    }

    Ok(())
}

/// Run the interactive setup.
///
/// # Errors
///
/// Returns an error when the setup cannot complete.
pub async fn setup(config: &mut Config, lowvram: bool) -> AppResult<()> {
    let options = crate::setup::SetupOptions { lowvram };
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
    verify: bool,
) -> AppResult<()> {
    let options = crate::refresh::RefreshOptions {
        image_override,
        verify,
    };
    crate::refresh::run_refresh(config, options).await
}
