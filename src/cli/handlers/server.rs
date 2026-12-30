// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The commands that work with the running server.

use std::io::{IsTerminal, Write, stdout};

use crate::{
    cli::{
        args::{ModelsCmd, StatusArgs, server::EngineKnobs},
        handlers::{machine::print_machine_flat, models::run, status_view::print_cli},
        output::{hint, info, scheme, warn},
        report::{print_json, print_warnings}
    },
    config::Config,
    error::AppResult,
    install::staleness,
    registry::model_state,
    server::{
        last_used_model, running_model_key_async, server_status, start_server_only,
        status::{build_status_report, collect_warnings},
        stop_server
    },
    system::report::detect_and_check,
    weights::loom_package_dir
};

/// Show the server status.
///
/// The report is about the machine and the engine: what the machine is,
/// whether the server runs, which version, when the updates were checked
/// last. The models have their own report, `xenon model status`. With
/// `--json` the same facts go out as one machine-readable document.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
/// * `args` — the detailed, watch, and json flags.
///
/// # Errors
///
/// Returns an error when the server status cannot be read.
pub async fn status(config: &Config, args: StatusArgs) -> AppResult<()> {
    if args.json.json {
        return status_json(config).await;
    }
    status_human(config, args).await
}

/// Print the status as one JSON document and exit.
///
/// The document carries the schema version, the raw facts, and the warnings
/// with their codes. A failure travels back to the caller, which prints the
/// error document on stdout and exits with the code of its class.
///
/// # Errors
///
/// Returns an error when the report cannot be built.
async fn status_json(config: &Config) -> AppResult<()> {
    let built = {
        let _spin = crate::cli::spinner::Spinner::start("Reading the machine and the server...");
        build_status_report(config).await
    };
    match built {
        Ok(report) => print_json(&report),
        Err(error) => Err(error)
    }
}

/// Print the status for the eye: the warnings on top, the flat sections
/// below, and the watch loop when asked.
///
/// # Errors
///
/// Returns an error when the server status cannot be read.
async fn status_human(config: &Config, args: StatusArgs) -> AppResult<()> {
    let colors = scheme();
    let (machine, check) = detect_and_check(config.models_dir.as_deref());
    let interval = args.watch.filter(|seconds| *seconds > 0);
    loop {
        let status = {
            let _spin = crate::cli::spinner::Spinner::start("Reading the server status...");
            server_status(config).await?
        };
        {
            let mut out = stdout().lock();
            if interval.is_some() && stdout().is_terminal() {
                let _ = out.write_all(b"\x1b[2J\x1b[H");
                out.flush()?;
            }
            print_cli(colors);
            let warnings = collect_warnings(&status, &check, staleness().as_deref());
            print_warnings(&warnings, colors);
            let _ = out.write_all(b"\n");
            print_machine_flat(&machine, colors);
            let _ = out.write_all(b"\n");
            status.print(colors, args.detailed);
        }
        let Some(seconds) = interval else {
            return Ok(());
        };
        tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
    }
}

/// Start the server, with the last used model unless the settings turn the
/// autoload off.
///
/// # Errors
///
/// Returns an error when the server cannot be started.
pub async fn start(config: &Config) -> AppResult<()> {
    if let Some(key) = start_autoload_model(config).await? {
        info(&format!(
            "Autoload: the server starts with {} — the last used model.",
            key.display_label()
        ));
        return run(
            config,
            ModelsCmd::Use {
                model:  Some(key.to_string()),
                force:  false,
                detach: false,
                engine: EngineKnobs::default()
            },
            scheme()
        )
        .await;
    }
    start_server_only(config).await
}

/// The model `xenon start` loads with the server, when it loads one.
///
/// The last used model autoloads by default; `HALOGEN_AUTOLOAD_MODEL=0`
/// turns it off. Nothing loads while a model already runs or while no model
/// was used yet. A last used model that is not installed starts the server
/// alone and names the model to install. The install state does not gate
/// the load when the configured checkpoint names a Loom program package:
/// the package carries its own program, and the weights folder plays no part.
///
/// # Errors
///
/// Returns an error when the running model cannot be read.
async fn start_autoload_model(config: &Config) -> AppResult<Option<crate::registry::ModelKey>> {
    let running = running_model_key_async().await?;
    let last_used = last_used_model();
    let Some(key) = autoload_selected(config.halogen_autoload_model, running, last_used) else {
        return Ok(None);
    };
    if loom_package_dir(config).is_none() {
        let state = model_state(key, config);
        if state == crate::registry::ModelState::Missing {
            warn(&format!(
                "The last used model ({}) is not installed, so the server starts without it.",
                key.display_label()
            ));
            hint(&format!("Install it: `xenon model install {key}`"));
            return Ok(None);
        }
        if state == crate::registry::ModelState::Partial {
            warn(&format!(
                "The last used model ({}) misses a file the upstream lists; it starts with what is on disk.",
                key.display_label()
            ));
            hint(&format!(
                "`xenon model install {key}` finishes the set when you want it complete."
            ));
        }
    }
    Ok(Some(key))
}

/// The autoload decision: the last used model when the setting leaves it on
/// and no model runs yet.
///
/// # Arguments
///
/// * `setting` — the `HALOGEN_AUTOLOAD_MODEL` value; `None` means the default,
///   which is on.
/// * `running` — the model that runs now, when one runs.
/// * `last_used` — the model used last, when one was used.
fn autoload_selected(
    setting: Option<bool>,
    running: Option<crate::registry::ModelKey>,
    last_used: Option<crate::registry::ModelKey>
) -> Option<crate::registry::ModelKey> {
    if !setting.unwrap_or(true) || running.is_some() {
        return None;
    }
    last_used
}

/// Stop the running server.
///
/// # Errors
///
/// Returns an error when the server cannot be stopped.
pub async fn stop(_config: &Config) -> AppResult<()> {
    stop_server().await?;
    match last_used_model() {
        Some(key) => hint(&format!(
            "Next: start the server with the last used model ({key}) — `xenon start`"
        )),
        None => hint("Next: start the server — `xenon start`")
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::autoload_selected;
    use crate::registry::ModelKey;

    #[test]
    fn the_default_autoloads_the_last_used_model() {
        assert_eq!(
            autoload_selected(None, None, Some(ModelKey::Qwen4_35B)),
            Some(ModelKey::Qwen4_35B)
        );
    }

    #[test]
    fn an_explicit_on_autoloads_too() {
        assert_eq!(
            autoload_selected(Some(true), None, Some(ModelKey::Qwen)),
            Some(ModelKey::Qwen)
        );
    }

    #[test]
    fn an_explicit_off_never_autoloads() {
        assert_eq!(
            autoload_selected(Some(false), None, Some(ModelKey::Qwen)),
            None
        );
    }

    #[test]
    fn a_running_model_blocks_the_autoload() {
        assert_eq!(
            autoload_selected(Some(true), Some(ModelKey::Qwen), Some(ModelKey::Qwen4_35B)),
            None
        );
    }

    #[test]
    fn no_last_used_model_autoloads_nothing() {
        assert_eq!(autoload_selected(Some(true), None, None), None);
        assert_eq!(autoload_selected(None, None, None), None);
    }
}
