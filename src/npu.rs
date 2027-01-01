// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! NPU sidecar domain: manifest, check, fetch, probe, host, stop, autostart.

use std::{path::PathBuf, sync::Arc};

use crate::{
    cli::spinner::Spinner,
    config::Config,
    error::AppResult,
    knowledge::upstream::Step,
    registry::npu::{ModelCheckResult, NpuManifest, npu_dir, npu_models}
};

pub mod autostart;
pub mod check_fetch;
pub mod host;
pub mod manifest;
pub mod probe;
pub mod stop;

pub use autostart::{
    AutostartEnableOutcome, AutostartState, autostart_disable, autostart_enable, autostart_status
};
pub use check_fetch::{check_npu_models, fetch_npu_models};
pub use host::{FirmwareState, InstallNote, IommuState, host_check, host_install};
pub use manifest::load_manifest;
pub use probe::{ProbeOutcome, probe_npu_models};
pub use stop::stop_model;

/// The model ids `HALOGEN_NPU_MODELS` names, trimmed and without blanks.
#[must_use]
pub fn configured_npu_ids(config: &Config) -> Vec<String> {
    npu_models(config)
        .unwrap_or_default()
        .split(',')
        .map(|entry| entry.trim().to_string())
        .filter(|entry| !entry.is_empty())
        .collect()
}

/// Read the NPU manifest, then check the named models on disk, every model
/// checked at once on its own blocking task.
///
/// # Errors
///
/// Returns an error when the manifest cannot be read.
pub(crate) async fn checked_on_disk(
    config: &Config,
    ids: &[String]
) -> AppResult<Vec<ModelCheckResult>> {
    let spin = Spinner::start("Reading the NPU manifest...");
    let manifest = load_manifest(config).await?;
    let step = |message: &str| spin.stage(message);
    let results = checked_in_parallel(manifest, ids, npu_dir(), Some(&step)).await;
    Ok(results.into_iter().flatten().collect())
}

/// Check the named models against the manifest, every check on its own
/// blocking task. The step hook, when the caller brings one, names the
/// model whose check runs, so no stage sits silent for longer than one
/// check. The results keep the order of the ids; a name the
/// manifest does not carry stays `None`.
pub(crate) async fn checked_in_parallel(
    manifest: NpuManifest,
    ids: &[String],
    npu_dir: PathBuf,
    step: Option<Step<'_>>
) -> Vec<Option<ModelCheckResult>> {
    let mut pending: Vec<String> = ids.to_vec();
    if let (Some(first), Some(step)) = (pending.first(), step) {
        step(&format!("Checking the NPU model files for {first}..."));
    }
    let manifest = Arc::new(manifest);
    let dir = Arc::new(npu_dir);
    let mut set = tokio::task::JoinSet::new();
    for (index, id) in ids.iter().enumerate() {
        let manifest = Arc::clone(&manifest);
        let id = id.clone();
        let dir = Arc::clone(&dir);
        set.spawn_blocking(move || {
            let result = manifest.check_model(&id, &dir);
            (index, result)
        });
    }
    let mut placed: Vec<Option<ModelCheckResult>> = (0..ids.len()).map(|_| None).collect();
    while let Some(joined) = set.join_next().await {
        if let Ok((index, result)) = joined {
            placed[index] = result;
            if let Some(landed) = ids.get(index) {
                pending.retain(|id| id != landed);
            }
            if let (Some(step), Some(next)) = (step, pending.first()) {
                step(&format!("Checking the NPU model files for {next}..."));
            }
        }
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_models(value: &str) -> Config {
        Config {
            halogen_npu_models: Some(value.to_string()),
            ..Config::default()
        }
    }

    #[test]
    fn configured_ids_are_trimmed_and_blanks_drop() {
        assert_eq!(
            configured_npu_ids(&with_models(" first , , second ,")),
            ["first", "second"]
        );
    }

    #[test]
    fn no_named_models_without_the_setting() {
        assert_eq!(configured_npu_ids(&Config::default()), Vec::<String>::new());
    }

    #[test]
    fn a_blank_models_setting_names_nothing() {
        assert_eq!(
            configured_npu_ids(&with_models(" , ")),
            Vec::<String>::new()
        );
    }
}
