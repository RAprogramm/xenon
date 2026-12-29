// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The description `xenon upgrade --dry-run` prints: what every scope of the
//! upgrade would change, and the command that applies it.
//!
//! The scopes go through the same functions the upgrade runs, read in the same
//! order, so the description cannot name a change the upgrade does not make.
//! Nothing here pulls, stops, downloads, rewrites, or rebuilds.

use crate::{
    cli::output::{
        dry_run::{close, open},
        field
    },
    config::{Config, images::tag_of},
    refresh::{UpgradeOptions, UpgradeScope, engine_changed, upgrade_target},
    registry::npu::npu_models,
    server::server_running
};

/// Print what the upgrade would change, scope by scope, and the command that
/// applies it.
///
/// # Arguments
///
/// * `scopes` — the parts of the machine the upgrade covers.
/// * `config` — the loaded configuration.
/// * `options` — the upgrade the description belongs to.
pub fn print(scopes: &[UpgradeScope], config: &Config, options: &UpgradeOptions) {
    open("Upgrade");
    for scope in scopes {
        match scope {
            UpgradeScope::Engine => engine(config, options),
            UpgradeScope::Models => models(config),
            UpgradeScope::Npu => npu(config),
            UpgradeScope::Cli => cli()
        }
    }
    close(&command(scopes, options), "apply the update");
}

/// The engine scope: the pull, the stop it forces, and the settings it writes.
fn engine(config: &Config, options: &UpgradeOptions) {
    let current = config
        .halogen_image
        .clone()
        .unwrap_or_else(|| "not set".to_string());
    let target = upgrade_target(&current, options.image_override.as_deref());
    if !engine_changed(&current, &target) && options.image_override.is_none() {
        field(
            "Halogen Flash",
            &format!("{} is up to date (no pull, no stop)", tag_of(&target))
        );
        return;
    }
    field("Halogen Flash", &format!("pull {target}"));
    if server_running() {
        field("Halogen Flash", "stop running models (downtime begins)");
    } else {
        field("Halogen Flash", "no running models to stop");
    }
    field("Halogen Flash", "rewrite HALOGEN_IMAGE in config");
    field("Halogen Flash", "prune old versions");
}

/// The model scope: the version prompt, the recheck, and the download.
fn models(config: &Config) {
    let image = config.halogen_image.clone().unwrap_or_default();
    field(
        "Models",
        "model version switch prompt (rewrite HALOGEN_CHECKPOINT in config when it changes)"
    );
    field(
        "Models",
        &format!("recheck the model files against Hugging Face for {image}")
    );
    field("Models", "download missing or changed model files");
}

/// The NPU scope: the models the settings name and nothing else.
fn npu(config: &Config) {
    let Some(ids) = npu_models(config) else {
        field(
            "NPU",
            "no models named in HALOGEN_NPU_MODELS (nothing to fetch)"
        );
        return;
    };
    let named: Vec<&str> = ids.split(',').map(str::trim).collect();
    field("NPU", &format!("fetch models: {}", named.join(", ")));
}

/// The CLI scope: the rebuild and the install of the binary.
fn cli() {
    field("CLI", "rebuild and install the Xenon binary");
}

/// The command that applies the change the description names.
///
/// The scopes come back as their flags, so a scoped dry run points at the same
/// scope. Every scope named is the plain command instead, because the plain
/// command already covers all of them. The failure summary of the run reuses
/// it, so the command it names is the one the reader can run again.
///
/// # Arguments
///
/// * `scopes` — the parts of the machine the command covers.
/// * `options` — the upgrade the command belongs to.
pub fn command(scopes: &[UpgradeScope], options: &UpgradeOptions) -> String {
    let mut words: Vec<String> = vec![String::from("xenon upgrade")];
    if !covers_everything(scopes) {
        words.extend(scopes.iter().map(|scope| flag_of(*scope).to_string()));
    }
    if let Some(image) = &options.image_override {
        words.push(format!("--image {image}"));
    }
    words.join(" ")
}

/// Whether the scopes named cover every part of the machine.
fn covers_everything(scopes: &[UpgradeScope]) -> bool {
    [
        UpgradeScope::Engine,
        UpgradeScope::Models,
        UpgradeScope::Npu,
        UpgradeScope::Cli
    ]
    .iter()
    .all(|scope| scopes.contains(scope))
}

/// The flag that names one scope of the upgrade.
const fn flag_of(scope: UpgradeScope) -> &'static str {
    match scope {
        UpgradeScope::Engine => "--engine",
        UpgradeScope::Models => "--models",
        UpgradeScope::Npu => "--npu",
        UpgradeScope::Cli => "--cli"
    }
}
