// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The commands that prepare and refresh the machine.

use crate::{config::Config, error::AppResult, registry::upstream::EngineUpdate};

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

    let (machine, check) = crate::system::report::detect_and_check(config.models_dir.as_deref());

    heading(colors, "Xenon — the machine");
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

    let configured = crate::config::source_path().exists();
    if configured {
        ok("The settings are in place");
    } else {
        warn("There are no settings yet");
    }

    let qwen_dir = crate::registry::model_dir(crate::registry::models::ModelKey::Qwen, config);
    let weights_ready = qwen_dir.exists();
    if weights_ready {
        ok(&format!("Qwen3.8-Flash-Next is in {}", qwen_dir.display()));
    } else {
        warn("Qwen3.8-Flash-Next is not here yet");
    }

    if crate::server::server_running() {
        ok("Halogen Flash runs");
        println!();
        info("Run `xenon` to see the full status.");
    } else {
        info("Halogen Flash does not run");
        println!();
        info("Run `xenon model use` to start the last-used model.");
        info("Run `xenon model list` to choose a model.");
    }

    if crate::server::setup_running() {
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
/// # Errors
///
/// Returns an error when the bootstrap fails.
async fn bootstrap(config: &Config, lowvram: bool, yes: bool) -> AppResult<()> {
    use crate::cli::output::{ask_yes_no, info};

    let interactive = atty::is(atty::Stream::Stdin);
    let proceeds = yes || (interactive && ask_yes_no("Set the machine up now?", true)?);
    if !proceeds {
        info("Run `xenon init` any time to set the machine up.");
        return Ok(());
    }

    let mut owned = config.clone();
    crate::setup::run_setup(
        &mut owned,
        crate::setup::SetupOptions {
            lowvram
        }
    )
    .await
}

/// Check the CLI itself, the engine, the models, and the NPU sidecars for
/// updates.
///
/// The upstream registry cache is refreshed; the report reads it and states
/// what is new. Nothing is downloaded or replaced.
///
/// # Errors
///
/// Returns an error when the registry cannot be reached.
pub async fn update(config: &Config) -> AppResult<()> {
    use comfy_table::{Cell, Color, ContentArrangement, Table, presets};

    use crate::cli::output::{field, ok, scheme};

    let colors = scheme();
    println!(
        "{}",
        colors.colorize("bold", "Update — what the upstream has")
    );

    let registry = crate::registry::upstream::refresh().await?;

    let mut table = Table::new();
    table
        .load_style(presets::UTF8_FULL_CONDENSED)
        .set_content_arrangement(ContentArrangement::Dynamic);

    let cli_cell = crate::dev::install::staleness().map_or_else(
        || Cell::new("up to date").fg(Color::Green),
        |reason| Cell::new(reason).fg(Color::Yellow)
    );
    table.add_row(vec![Cell::new("CLI"), cli_cell]);

    let engine_row = match crate::registry::upstream::engine_update(config) {
        EngineUpdate::Current => Cell::new("up to date").fg(Color::Green),
        EngineUpdate::Available(verdict) => Cell::new(verdict).fg(Color::Yellow),
        EngineUpdate::NotChecked => {
            Cell::new("not checked — run `xenon update`").fg(Color::DarkGrey)
        }
    };
    table.add_row(vec![Cell::new("Engine"), engine_row]);

    for key in crate::registry::MODEL_KEYS {
        let on_disk = crate::registry::model_state(*key, config);
        let catalog = registry.model(key.upstream_key()).is_some();
        let state = match (on_disk, catalog) {
            (crate::registry::ModelState::Complete, _) => "installed".to_string(),
            (crate::registry::ModelState::Partial, _) => {
                format!("partial — run `xenon model install {key}` to finish")
            }
            (crate::registry::ModelState::Missing, true) => {
                format!("available — run `xenon model install {key}`")
            }
            (crate::registry::ModelState::Missing, false) => "not in the catalog".to_string()
        };
        let cell = if on_disk == crate::registry::ModelState::Complete {
            Cell::new(state).fg(Color::Green)
        } else if on_disk == crate::registry::ModelState::Partial || catalog {
            Cell::new(state).fg(Color::Yellow)
        } else {
            Cell::new(state).fg(Color::DarkGrey)
        };
        table.add_row(vec![Cell::new(key.to_string()), cell]);
    }

    let (npu_text, npu_color) = npu_catalog_row(&registry.npu);
    table.add_row(vec![
        Cell::new("NPU catalog"),
        Cell::new(&npu_text).fg(npu_color),
    ]);

    let freshness = crate::weights::freshness_for(
        config,
        crate::registry::models::ModelKey::Qwen,
        crate::registry::model_dir(crate::registry::models::ModelKey::Qwen, config).as_path()
    )?;
    let files_cell = match freshness.as_deref() {
        Some("current") => {
            Cell::new("current — the same as the listing on Hugging Face").fg(Color::Green)
        }
        Some("changed") => {
            Cell::new("changed upstream — run `xenon upgrade --models`").fg(Color::Yellow)
        }
        _ => Cell::new("—").fg(Color::DarkGrey)
    };
    table.add_row(vec![Cell::new("Model files"), files_cell]);
    println!("{table}");

    let named = crate::registry::npu::npu_models(config).unwrap_or_default();
    if !named.is_empty() {
        field(
            "NPU models",
            &format!(
                "{named} — check them: `xenon model npu check`, fetch the missing: `xenon upgrade --npu`"
            )
        );
    }

    ok("The registry cache is fresh.");
    crate::cli::output::hint(
        "Next: apply what is new — `xenon upgrade`, or a scope — `xenon upgrade --engine --yes`"
    );
    Ok(())
}

/// The NPU catalog row: what the live read found beside the static list.
fn npu_catalog_row(
    entries: &[crate::registry::upstream::UpstreamNpu]
) -> (String, comfy_table::Color) {
    if entries.is_empty() {
        return (
            "the catalog was not read — the static list answers".to_string(),
            comfy_table::Color::DarkGrey
        );
    }
    let new_names: Vec<&str> = entries
        .iter()
        .filter(|entry| !entry.known)
        .map(|entry| entry.name.as_str())
        .collect();
    if new_names.is_empty() {
        (
            format!(
                "{} models, all known — `xenon model npu list` shows them",
                entries.len()
            ),
            comfy_table::Color::Green
        )
    } else {
        (
            format!(
                "{} models; new upstream: {}",
                entries.len(),
                new_names.join(", ")
            ),
            comfy_table::Color::Yellow
        )
    }
}

/// Apply the updates the update command found.
///
/// # Arguments
///
/// * `config` — the loaded configuration; the engine scope may rewrite it.
/// * `options` — the scopes and the behavior of the upgrade.
///
/// # Errors
///
/// Returns an error when an update step fails.
pub async fn upgrade(
    config: &mut Config,
    options: crate::refresh::UpgradeOptions
) -> AppResult<()> {
    use crate::{
        cli::output::{ok, scheme},
        refresh::UpgradeScope
    };

    let everything = options.scopes.is_empty();
    let scopes = if everything {
        vec![
            UpgradeScope::Engine,
            UpgradeScope::Models,
            UpgradeScope::Npu,
            UpgradeScope::Cli,
        ]
    } else {
        options.scopes.clone()
    };
    let colors = scheme();
    println!("{}", colors.colorize("bold", "Upgrade"));

    for scope in &scopes {
        match scope {
            UpgradeScope::Engine => {
                let image_override = options.image_override.clone();
                crate::refresh::upgrade_engine(config, image_override, options.yes).await?;
            }
            UpgradeScope::Models => {
                let image = config.halogen_image.clone().unwrap_or_default();
                crate::refresh::upgrade_models(config, &image, options.yes).await?;
            }
            UpgradeScope::Npu => {
                crate::refresh::upgrade_npu(config).await?;
            }
            UpgradeScope::Cli => {
                if let Err(error) = crate::dev::install::run() {
                    if everything {
                        crate::cli::output::warn(&format!(
                            "The CLI binary did not install: {error}"
                        ));
                    } else {
                        return Err(error);
                    }
                }
            }
        }
    }

    let applied: Vec<&str> = scopes
        .clone()
        .iter()
        .map(|scope| match scope {
            crate::refresh::UpgradeScope::Engine => "engine",
            crate::refresh::UpgradeScope::Models => "models",
            crate::refresh::UpgradeScope::Npu => "npu",
            crate::refresh::UpgradeScope::Cli => "cli"
        })
        .collect();
    let stamp = chrono::Utc::now().format("%Y-%m-%d-%H%M");
    crate::config::state::set_last_upgrade(&format!("{stamp}-{}", applied.join(".")))?;

    ok("The upgrade is done.");
    crate::cli::output::hint(
        "Next: start the server — `xenon start`, or load a model — `xenon model use <model>`"
    );
    Ok(())
}
