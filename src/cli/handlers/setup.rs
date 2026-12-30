// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The commands that prepare and refresh the machine.

use std::io::{Write, stdout};

use crate::{
    cli::{
        handlers::machine::{print_machine, print_requirements},
        output::have
    },
    config::{Config, source_path},
    error::AppResult,
    registry::model_dir,
    server::{server_running, setup_running},
    setup::run_setup,
    system::report::detect_and_check
};

mod added_rows;
mod npu_rows;
mod update;

pub use update::update;

/// Check the machine and report what is missing.
///
/// When the settings or the model files are missing, the bootstrap runs: the
/// configuration, the engine image, the weights, the integrations.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
/// * `lowvram` — bootstrap with the smaller ht43 checkpoint.
/// * `yes` — bootstrap without the questions.
///
/// # Errors
///
/// Returns an error when the machine state cannot be read or the bootstrap
/// fails.
pub async fn init(config: &Config, lowvram: bool, yes: bool) -> AppResult<()> {
    use crate::cli::output::{heading, info, ok, scheme, warn};
    let colors = scheme();
    let (machine, check) = detect_and_check(config.models_dir.as_deref());
    heading(colors, "Xenon — the machine");
    {
        let mut out = stdout().lock();
        let _ = out.write_all(b"\n");
        print_machine(&machine, colors);
        let _ = out.write_all(b"\n");
        print_requirements(&check, colors);
        let _ = out.write_all(b"\n");
    }
    heading(colors, "Setup");
    for tool in ["podman", "curl"] {
        if have(tool) {
            ok(&format!("{tool} is on the path"));
        } else {
            warn(&format!("{tool} is not on the path — install it"));
        }
    }
    let configured = source_path().exists();
    if configured {
        ok("The settings are in place");
    } else {
        warn("There are no settings yet");
    }
    let qwen_key = crate::registry::models::ModelKey::Qwen;
    let qwen_label = qwen_key.display_label();
    let qwen_dir = model_dir(qwen_key, config);
    let weights_ready = qwen_dir.exists();
    if weights_ready {
        ok(&format!("{qwen_label} is in {}", qwen_dir.display()));
    } else {
        warn(&format!("{qwen_label} is not here yet"));
    }
    if server_running() {
        ok("Halogen Flash runs");
        println!();
        info("Run `xenon` to see the full status.");
    } else {
        info("Halogen Flash does not run");
        println!();
        info("Run `xenon model use` to start the last-used model.");
        info("Run `xenon model list` to choose a model.");
    }
    if setup_running() {
        println!();
        warn("The setup runs in the background right now.");
        return Ok(());
    }
    if !configured || !weights_ready {
        println!();
        bootstrap(config, lowvram, yes).await?;
    }
    Ok(())
}

/// Run the bootstrap when the caller agrees to it.
///
/// The agreement is the question itself: `--yes` answers it, a terminal puts
/// it to the reader, and a run with neither fails instead of taking the
/// default answer and downloading the model files.
///
/// # Errors
///
/// Returns an error when no one can answer, the reader declines, or the
/// bootstrap fails.
async fn bootstrap(config: &Config, lowvram: bool, yes: bool) -> AppResult<()> {
    use crate::cli::output::{ask_yes_no, info};
    if !yes && !ask_yes_no("Set the machine up now?", true)? {
        info("Run `xenon init` any time to set the machine up.");
        return Ok(());
    }
    let mut owned = config.clone();
    let options = crate::setup::SetupOptions {
        lowvram
    };
    run_setup(&mut owned, &options).await
}
