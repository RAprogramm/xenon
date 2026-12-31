// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The refresh the machine applies: the engine, the models, the NPU
//! sidecars, and the CLI itself.

use std::fs::read_dir;

use crate::{
    cli::output::{hint, warn},
    config::{Config, state::set_last_upgrade},
    error::{AppError, AppResult},
    install::run as run_install,
    paths,
    refresh::{prompt_prune_stale_folders, upgrade_engine, upgrade_models, upgrade_npu},
    registry::upstream::refresh,
    size::gib_of
};

mod plan;

/// Apply the updates the update command found.
///
/// The run opens with the full refresh of the upstream registry the update
/// command runs. The engine, model, and NPU scopes read that answer and stop
/// the run when it could not be gathered, and the dry-run description prints
/// regardless, so a model listing that keeps failing never blocks a
/// description that needs no catalog. A run that names a catalog-dependent
/// scope before the CLI rebuild never reaches the rebuild, because the run
/// stops at the failed scope; `xenon upgrade --cli` alone is unaffected, as
/// the CLI rebuild needs no catalog. The engine pull, the model quants, the
/// NPU sidecars, and the CLI rebuild run as the scopes the command names. A
/// full upgrade — the command named no scope flags — warns when the CLI
/// rebuild fails and finishes; a run that names the CLI scope alone fails
/// with it. A scope that fails after others already landed names them and the
/// command that continues, then the error travels on unchanged. Under
/// `--dry-run` the description prints before any of them touches the machine
/// and nothing runs.
///
/// # Errors
///
/// Returns an error when a catalog-dependent scope runs without a refreshed
/// catalog, when a scope of the refresh fails and the run does not treat it
/// as a warning, or when the upgrade cannot write its state file.
pub async fn run_up(
    config: &mut Config,
    options: crate::refresh::UpgradeOptions
) -> AppResult<()> {
    use crate::{
        cli::output::{ok, scheme},
        refresh::UpgradeScope
    };
    let catalog = refresh().await;
    let everything = options.all_scopes;
    let scopes = options.scopes.clone();
    if options.dry_run {
        plan::print(&scopes, config, &options);
        return Ok(());
    }
    let colors = scheme();
    println!("{}", colors.colorize("bold", "Upgrade"));
    let mut applied: Vec<&'static str> = Vec::new();
    for scope in &scopes {
        tracing::info!(scope = ?scope, "the upgrade scope begins");
        let outcome = match scope {
            UpgradeScope::Engine => match &catalog {
                Ok(_) => {
                    let image_override = options.image_override.clone();
                    upgrade_engine(config, image_override, options.yes).await
                }
                Err(error) => Err(catalog_unavailable(error))
            },
            UpgradeScope::Models => match &catalog {
                Ok(_) => {
                    let image = config.halogen_image.clone().unwrap_or_default();
                    upgrade_models(config, &image, options.yes).await
                }
                Err(error) => Err(catalog_unavailable(error))
            },
            UpgradeScope::Npu => match &catalog {
                Ok(_) => upgrade_npu(config).await,
                Err(error) => Err(catalog_unavailable(error))
            },
            UpgradeScope::Cli => match run_install() {
                Ok(()) => Ok(()),
                Err(error) if everything => {
                    warn(&format!("The CLI binary did not install: {error}"));
                    Ok(())
                }
                Err(error) => Err(error)
            }
        };
        if let Err(error) = outcome {
            if !applied.is_empty() {
                warn(&format!(
                    "The upgrade applied {}, then stopped. Run {} again to finish.",
                    joined(&applied),
                    plan::command(&scopes, &options)
                ));
            }
            return Err(error);
        }
        applied.push(name_of(*scope));
    }
    prompt_prune_stale_folders(options.yes)?;
    let stamp = jiff::Timestamp::now().strftime("%Y-%m-%d-%H%M");
    set_last_upgrade(&format!("{stamp}-{}", applied.join(".")))?;
    check_cache_budget(config)?;
    ok("The upgrade is done.");
    hint("Next: start the server — `xenon start`, or load a model — `xenon model use <model>`");
    Ok(())
}

/// The name the stamp and the failure summary carry for one scope.
const fn name_of(scope: crate::refresh::UpgradeScope) -> &'static str {
    match scope {
        crate::refresh::UpgradeScope::Engine => "engine",
        crate::refresh::UpgradeScope::Models => "models",
        crate::refresh::UpgradeScope::Npu => "npu",
        crate::refresh::UpgradeScope::Cli => "cli"
    }
}

/// The error a catalog-dependent scope returns when the upstream catalog
/// could not be gathered.
///
/// # Arguments
///
/// * `error` — the refresh failure that left the catalog unavailable.
fn catalog_unavailable(error: &AppError) -> AppError {
    AppError::NetworkError {
        message: format!("the upstream catalog could not be gathered: {error}")
    }
}

/// The names as one reader-friendly list: `a`, `a and b`, or `a, b, and c`.
fn joined(names: &[&str]) -> String {
    match names {
        [one] => (*one).to_string(),
        [first, last] => format!("{first} and {last}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
        [] => String::new()
    }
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
