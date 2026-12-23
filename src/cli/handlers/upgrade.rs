// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The refresh the machine applies: the engine, the models, the NPU
//! sidecars, and the CLI itself.

use std::fs::read_dir;

use crate::{
    cli::output::{hint, warn},
    config::{Config, images::tag_of, state::set_last_upgrade},
    dev::install::run as run_install,
    error::AppResult,
    paths,
    refresh::{
        engine_changed, prompt_prune_stale_folders, upgrade_engine, upgrade_models, upgrade_npu,
        upgrade_target
    },
    registry::npu::npu_models,
    server::server_running
};

pub async fn run_up(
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
                if let Err(error) = run_install() {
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
///
/// # Errors
///
/// Returns an error when a scope of the refresh fails or the plan cannot
/// be applied.
pub async fn run_up(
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
                if let Err(error) = run_install() {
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
