// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The commands that prepare and refresh the machine.

use std::{
    fs::read_dir,
    io::{IsTerminal, stdin}
};

use comfy_table::{Cell, Color, ContentArrangement, Table, presets};

use crate::{
    cli::{
        handlers::machine::{print_machine, print_requirements},
        output::{have, hint, ok, scheme, warn}
    },
    config::{Config, images::tag_of, source_path, state::set_last_upgrade},
    dev::install::{run, staleness},
    error::{AppError, AppResult},
    knowledge::upstream::{note, refresh_if_stale},
    npu::{checked_in_parallel, configured_npu_ids, load_manifest},
    paths,
    refresh::{
        engine_changed, prompt_prune_stale_folders, upgrade_engine, upgrade_models, upgrade_npu,
        upgrade_target
    },
    registry::{
        model_dir, model_state,
        npu::{npu_dir, npu_models},
        upstream::{EngineUpdate, engine_update, refresh}
    },
    server::{server_running, setup_running},
    setup::run_setup,
    system::report::detect_and_check,
    weights::freshness_for
};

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
    println!();
    print_machine(&machine, colors);
    println!();
    print_requirements(&check, colors);
    println!();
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
    let qwen_dir = model_dir(crate::registry::models::ModelKey::Qwen, config);
    let weights_ready = qwen_dir.exists();
    if weights_ready {
        ok(&format!("Qwen3.8-Flash-Next is in {}", qwen_dir.display()));
    } else {
        warn("Qwen3.8-Flash-Next is not here yet");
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
/// # Errors
///
/// Returns an error when the bootstrap fails.
async fn bootstrap(config: &Config, lowvram: bool, yes: bool) -> AppResult<()> {
    use crate::cli::output::{ask_yes_no, info};
    let interactive = stdin().is_terminal();
    let proceeds = yes || (interactive && ask_yes_no("Set the machine up now?", true)?);
    if !proceeds {
        info("Run `xenon init` any time to set the machine up.");
        return Ok(());
    }
    let mut owned = config.clone();
    run_setup(
        &mut owned,
        crate::setup::SetupOptions {
            lowvram
        }
    )
    .await
}

/// Check the CLI itself, the engine, the installed models, and the NPU
/// sidecars for updates.
///
/// The upstream registry cache is refreshed; the report reads it and states
/// what is new. Every model that sits on disk is listed with its verdict —
/// current, or changed upstream — and the NPU models the configuration
/// names are listed with their disk state. Models that are not installed
/// are not listed: the command reports the machine, not the catalog.
/// Nothing is downloaded or replaced. The local upstream research refreshes
/// here when its facts grew stale, so the notes the table shows are current.
///
/// # Errors
///
/// Returns an error when the registry cannot be reached.
pub async fn update(config: &Config) -> AppResult<()> {
    let colors = scheme();
    println!(
        "{}",
        colors.colorize("light_blue", "Update — what the upstream has")
    );
    let installed: Vec<crate::registry::models::ModelKey> = crate::registry::MODEL_KEYS
        .iter()
        .copied()
        .filter(|key| model_state(*key, config).on_disk())
        .collect();
    let npu_ids = configured_npu_ids(config);
    let spin = crate::cli::spinner::Spinner::stepped(
        "Refreshing the registry...",
        (installed.len() + 3 + npu_ids.len()) as u64
    );
    let registry = refresh().await?;
    spin.advance();
    spin.stage("Reading the machine state...");
    spin.advance();
    spin.stage("Updating the upstream research...");
    let step = |message: &str| spin.stage(message);
    refresh_upstream_research(config, Some(&step)).await;
    spin.advance();
    let mut table = Table::new();
    table
        .load_style(presets::UTF8_FULL_CONDENSED)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(vec![
            Cell::new("COMPONENT")
                .fg(Color::Cyan)
                .add_attribute(comfy_table::Attribute::Bold),
            Cell::new("STATUS")
                .fg(Color::Cyan)
                .add_attribute(comfy_table::Attribute::Bold),
        ]);
    let cli_cell = staleness().map_or_else(
        || Cell::new("up to date").fg(Color::Green),
        |reason| Cell::new(reason).fg(Color::Yellow)
    );
    table.add_row(vec![Cell::new("CLI").fg(Color::White), cli_cell]);
    let engine_row = match engine_update(config) {
        EngineUpdate::Current => Cell::new("up to date").fg(Color::Green),
        EngineUpdate::Available(verdict) => Cell::new(verdict).fg(Color::Yellow),
        EngineUpdate::NotChecked => {
            Cell::new("not checked — run `xenon update`").fg(Color::DarkGrey)
        }
    };
    table.add_row(vec![Cell::new("Engine").fg(Color::White), engine_row]);
    for (key, state, color) in model_rows(config, installed, &spin).await? {
        table.add_row(vec![
            Cell::new(key.to_string()).fg(Color::White),
            Cell::new(state).fg(color),
        ]);
    }
    npu_model_rows(config, &mut table, &spin, &npu_ids).await;
    let (npu_text, npu_color) = npu_catalog_row(&registry.npu);
    table.add_row(vec![
        Cell::new("NPU catalog").fg(Color::White),
        Cell::new(&npu_text).fg(npu_color),
    ]);
    drop(spin);
    println!("{table}");
    ok("The registry cache is fresh.");
    hint("Next: apply what is new — `xenon upgrade`, or a scope — `xenon upgrade --engine --yes`");
    Ok(())
}

/// Check every installed model against the catalog, all checks running at
/// once, and step the bar forward as each one lands. The state is read
/// here, after the registry refresh, so the rows never argue with the
/// freshness the same table prints.
///
/// The rows come back in the order the models were given.
///
/// # Arguments
///
/// * `config` — the configuration the checkpoints come from.
/// * `installed` — the models on disk, in table order.
/// * `spin` — the guard the check names its stage on and steps forward.
///
/// # Errors
///
/// Returns an error when a check cannot run.
async fn model_rows(
    config: &Config,
    installed: Vec<crate::registry::models::ModelKey>,
    spin: &crate::cli::spinner::Spinner
) -> AppResult<
    Vec<(
        crate::registry::models::ModelKey,
        String,
        comfy_table::Color
    )>
> {
    use comfy_table::Color;
    spin.stage("Checking the model files...");
    let mut set = tokio::task::JoinSet::new();
    let mut rows: Vec<(
        usize,
        crate::registry::models::ModelKey,
        String,
        comfy_table::Color
    )> = Vec::new();
    for (index, key) in installed.into_iter().enumerate() {
        if model_state(key, config) == crate::registry::ModelState::Partial {
            rows.push((
                index,
                key,
                format!("partial — run `xenon model install {key}` to finish"),
                Color::Yellow
            ));
            spin.advance();
            continue;
        }
        let config = config.clone();
        set.spawn_blocking(move || {
            let freshness = freshness_for(&config, key, model_dir(key, &config).as_path());
            (index, key, freshness)
        });
    }
    while let Some(joined) = set.join_next().await {
        let (index, key, freshness) = joined.map_err(|error| AppError::Generic {
            message: format!("the model check was interrupted: {error}")
        })?;
        let freshness = freshness?;
        let (state, color) = match freshness.as_deref() {
            Some("changed") => (
                "installed, changed upstream — run `xenon upgrade --models`".to_string(),
                Color::Yellow
            ),
            Some("current") => ("installed, up to date".to_string(), Color::Green),
            _ => ("installed".to_string(), Color::Green)
        };
        rows.push((index, key, state, color));
        spin.advance();
    }
    rows.sort_by_key(|(index, ..)| *index);
    Ok(rows
        .into_iter()
        .map(|(_, key, state, color)| (key, state, color))
        .collect())
}

/// Add one row per NPU model the configuration names, with its disk state.
///
/// The manifest of the configured Halogen Flash decides what a complete
/// model is; a name the manifest does not carry is reported as such instead
/// of disappearing from the report. A manifest that cannot be read is named
/// in a warning, and the table carries the rest. Every model is checked at
/// once on its own thread, and the bar steps forward as each check lands.
///
/// # Arguments
///
/// * `config` — the configuration the named models come from.
/// * `table` — the table the rows land in.
/// * `spin` — the guard the check names its stage on and steps forward.
/// * `ids` — the model ids the configuration names.
async fn npu_model_rows(
    config: &Config,
    table: &mut comfy_table::Table,
    spin: &crate::cli::spinner::Spinner,
    ids: &[String]
) {
    if ids.is_empty() {
        return;
    }
    spin.stage("Reading the NPU manifest...");
    let manifest = match load_manifest(config).await {
        Ok(manifest) => manifest,
        Err(error) => {
            warn(&format!(
                "xenon could not read the NPU manifest: {error} — the NPU models are not listed"
            ));
            return;
        }
    };
    spin.stage("Checking the files on disk...");
    let results = checked_in_parallel(manifest, ids, npu_dir(), spin).await;
    for (id, result) in ids.iter().zip(results) {
        let (state, color) = match result {
            Some(result) if result.missing == 0 && result.wrong == 0 => {
                ("installed".to_string(), Color::Green)
            }
            Some(result) => (
                format!("{} — run `xenon upgrade --npu` to fetch", result.state),
                Color::Yellow
            ),
            None => (
                "not in the Halogen Flash manifest".to_string(),
                Color::DarkGrey
            )
        };
        table.add_row(vec![
            Cell::new(id.clone()).fg(Color::White),
            Cell::new(state).fg(color),
        ]);
    }
}

/// Refresh the local upstream research when its facts grew stale.
///
/// The update table reads the research notes from the local copy, so the
/// copy refreshes before the row is built. A failed refresh is a warning:
/// the table still answers with the notes the last run stored. The step
/// hook, when the caller brings one, names the element being parsed.
async fn refresh_upstream_research(
    config: &Config,
    step: Option<crate::knowledge::upstream::Step<'_>>
) {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    if let Err(error) = refresh_if_stale(config, now, step).await {
        warn(&format!(
            "The upstream research did not update: {error} — the stored notes stay."
        ));
    }
}

/// The NPU catalog row: what the live read found beside the static list.
///
/// A model the static catalog does not know carries the note the learn
/// research wrote, so the table says what the model is for, not only that
/// it appeared.
fn npu_catalog_row(
    entries: &[crate::registry::upstream::UpstreamNpu]
) -> (String, comfy_table::Color) {
    if entries.is_empty() {
        return (
            "the catalog was not read — the static list answers".to_string(),
            comfy_table::Color::DarkGrey
        );
    }
    let unknown: Vec<&crate::registry::upstream::UpstreamNpu> =
        entries.iter().filter(|entry| !entry.known).collect();
    if unknown.is_empty() {
        (
            format!(
                "{} models, all known — `xenon model npu list` shows them",
                entries.len()
            ),
            comfy_table::Color::Green
        )
    } else {
        let named: Vec<String> = unknown.iter().map(|entry| entry.name.clone()).collect();
        let notes: Vec<String> = unknown
            .iter()
            .filter_map(|entry| {
                note(&entry.name).map(|note| format!("{} ({})", entry.name, clipped(&note, 80)))
            })
            .collect();
        let mut row = format!(
            "{} models; new upstream: {}",
            entries.len(),
            named.join(", ")
        );
        if !notes.is_empty() {
            use std::fmt::Write as _;
            let _ = writeln!(row, "\nlearned notes: {}", notes.join("; "));
        }
        (row, comfy_table::Color::Yellow)
    }
}

/// The note trimmed to the width the table cell takes.
fn clipped(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let cut: String = text.chars().take(width).collect();
    format!("{cut}…")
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
    if options.plan {
        print_plan(&scopes, config, &options);
        return Ok(());
    }
    let colors = scheme();
    println!("{}", colors.colorize("bold", "Upgrade"));
    for scope in &scopes {
        match scope {
            UpgradeScope::Engine => {
                let image_override = options.image_override.clone();
                upgrade_engine(config, image_override, options.yes).await?;
            }
            UpgradeScope::Models => {
                let image = config.halogen_image.clone().unwrap_or_default();
                upgrade_models(config, &image, options.yes).await?;
            }
            UpgradeScope::Npu => {
                upgrade_npu(config).await?;
            }
            UpgradeScope::Cli => {
                if let Err(error) = run() {
                    if everything {
                        warn(&format!("The CLI binary did not install: {error}"));
                    } else {
                        return Err(error);
                    }
                }
            }
        }
    }
    prompt_prune_stale_folders(options.yes)?;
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
    let stamp = jiff::Timestamp::now().strftime("%Y-%m-%d-%H%M");
    set_last_upgrade(&format!("{stamp}-{}", applied.join(".")))?;
    check_cache_budget(config)?;
    ok("The upgrade is done.");
    hint("Next: start the server — `xenon start`, or load a model — `xenon model use <model>`");
    Ok(())
}

/// Check the whole cache folder against the budget and prune if needed.
///
/// The configuration's `HALOGEN_CACHE_DISK_GIB` sets the budget, and the
/// budget weighs everything under the cache folder: the prompt cache, the
/// knowledge base, and the upstream registry cache. When the folder crosses
/// the budget and `HALOGEN_CACHE_PRUNE_OLD` is on, the oldest
/// prompt-cache subtrees go first until the folder sits under the budget.
/// With the setting off, the hint names it instead.
fn check_cache_budget(config: &Config) -> AppResult<()> {
    use crate::cli::output::{hint, info, warn};
    let Some(budget) = config.halogen_cache_disk_gib else {
        return Ok(());
    };
    let cache = paths::cache_dir();
    let prompt = paths::prompt_cache_dir(config);
    if !cache.exists() {
        return Ok(());
    }
    let budget_bytes = budget.saturating_mul(1024 * 1024 * 1024);
    let used = paths::folder_bytes(&cache);
    if used <= budget_bytes {
        return Ok(());
    }
    warn(&format!(
        "The cache folder {cache} holds {used}, over the {budget} GiB budget. The prompt cache holds {prompt_used} of it.",
        cache = cache.display(),
        used = gib_of(used),
        budget = budget,
        prompt_used = gib_of(paths::folder_bytes(&prompt))
    ));
    if config.halogen_cache_prune_old != Some(true) {
        hint(&format!(
            "Set HALOGEN_CACHE_PRUNE_OLD=1 to delete the old prompt cache on upgrade, or delete {} yourself.",
            prompt.display()
        ));
        return Ok(());
    }
    let pruned = paths::prune_to_budget(&cache, &prompt, budget_bytes)?;
    if pruned.removed.is_empty() {
        warn(&format!(
            "The prompt cache holds {} and nothing older is left to delete. Raise HALOGEN_CACHE_DISK_GIB or delete {}.",
            gib_of(pruned.remaining_bytes),
            prompt.display()
        ));
        return Ok(());
    }
    info(&format!(
        "Deleted {} of prompt cache, the oldest subtrees first. The cache folder holds {}.",
        gib_of(pruned.freed_bytes),
        gib_of(pruned.remaining_bytes)
    ));
    if !pruned.under_budget {
        warn(&format!(
            "The cache folder still holds {left}, over the {budget} GiB budget. {holders} holds the rest.",
            left = gib_of(pruned.remaining_bytes),
            budget = budget,
            holders = holders_of(&cache, &prompt)
        ));
    }
    Ok(())
}

/// The size as the reader reads it: gibibytes when large, mebibytes or
/// kibibytes when small.
fn gib_of(bytes: u64) -> String {
    const GIB: u64 = 1024 * 1024 * 1024;
    const MIB: u64 = 1024 * 1024;
    if bytes >= GIB {
        format!("{} GiB", bytes / GIB)
    } else if bytes >= MIB {
        format!("{} MiB", bytes / MIB)
    } else {
        format!("{} KiB", bytes / 1024)
    }
}

/// What the cache folder holds beside the prompt cache, largest first, as
/// `name size` pairs the reader can act on.
fn holders_of(cache: &std::path::Path, prompt: &std::path::Path) -> String {
    let mut holders: Vec<(u64, String)> = read_dir(cache)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path() != prompt)
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            let bytes = if metadata.is_dir() {
                paths::folder_bytes(&entry.path())
            } else {
                metadata.len()
            };
            Some((bytes, entry.file_name().to_string_lossy().into_owned()))
        })
        .map(|(bytes, name)| (bytes, format!("{name} {}", gib_of(bytes))))
        .collect();
    holders.sort_by_key(|(bytes, _)| std::cmp::Reverse(*bytes));
    holders
        .into_iter()
        .take(3)
        .map(|(_, pair)| pair)
        .collect::<Vec<_>>()
        .join(", ")
}

fn print_plan(
    scopes: &[crate::refresh::UpgradeScope],
    config: &Config,
    options: &crate::refresh::UpgradeOptions
) {
    use crate::cli::output::{info, scheme};
    let colors = scheme();
    println!("{}", colors.colorize("bold", "Upgrade plan (dry-run)"));
    for scope in scopes {
        match scope {
            crate::refresh::UpgradeScope::Engine => print_engine_plan(config, options),
            crate::refresh::UpgradeScope::Models => print_models_plan(config),
            crate::refresh::UpgradeScope::Npu => print_npu_plan(config),
            crate::refresh::UpgradeScope::Cli => print_cli_plan()
        }
    }
    info("No changes applied (dry-run). Run without --plan to execute.");
}

fn print_engine_plan(config: &Config, options: &crate::refresh::UpgradeOptions) {
    use crate::cli::output::info;
    let current_image = config
        .halogen_image
        .clone()
        .unwrap_or_else(|| "not set".to_string());
    let new_image = upgrade_target(&current_image, options.image_override.as_deref());
    let changed = engine_changed(&current_image, &new_image);
    if !changed && options.image_override.is_none() {
        let tag = tag_of(&new_image);
        info(&format!(
            "Halogen Flash: {tag} is up to date (no pull, no stop)"
        ));
        return;
    }
    info(&format!("Halogen Flash: pull {new_image}"));
    if server_running() {
        info("Halogen Flash: stop running models (downtime begins)");
    } else {
        info("Halogen Flash: no running models to stop");
    }
    info("Halogen Flash: rewrite HALOGEN_IMAGE in config");
    info("Halogen Flash: prune old versions");
}

fn print_models_plan(config: &Config) {
    use crate::cli::output::info;
    let image = config.halogen_image.clone().unwrap_or_default();
    info("Models: model version switch prompt (rewrite HALOGEN_QUANT in config when it changes)");
    info(&format!(
        "Models: recheck the model files against Hugging Face for {image}"
    ));
    info("Models: download missing or changed model files");
}

fn print_npu_plan(config: &Config) {
    use crate::cli::output::info;
    let Some(ids) = npu_models(config) else {
        info("NPU: no models named in HALOGEN_NPU_MODELS (nothing to fetch)");
        return;
    };
    let id_list: Vec<String> = ids.split(',').map(str::trim).map(String::from).collect();
    info(&format!("NPU: fetch models: {}", id_list.join(", ")));
}

fn print_cli_plan() {
    use crate::cli::output::info;
    info("CLI: rebuild and install xenon binary");
}
