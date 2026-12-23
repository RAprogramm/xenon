// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Pre-flight check before starting a model.

use std::{env::var, path::Path};

use crate::{
    config::Config,
    error::{AppError, AppResult},
    model_catalog::info,
    registry::{
        LocalModel,
        models::ModelKey,
        npu::{host_memory_gib, npu_dir, npu_models}
    },
    system::{
        doctor::{Resident, floor_gib, floor_overrun, resident_set},
        machine::memory
    },
    weights::gibibytes_f64
};

/// Pre-flight check before starting a model.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn check_start_preflight(model: ModelKey) -> AppResult<()> {
    if var("XENON_SKIP_PREFLIGHT").unwrap_or_default() == "1" {
        return Ok(());
    }
    let min_mem = min_free_mem_gib_for_model(model);
    let free = host_memory_gib();
    if let Some(free_gib) = free
        && free_gib < min_mem
    {
        return Err(AppError::InsufficientResources {
            resource: "host memory".to_string(),
            have:     free_gib,
            need:     min_mem
        });
    }
    Ok(())
}

/// Refuse a serve whose models cross the host-memory floor.
///
/// The NPU models live in host memory the server reads from, and the server
/// answers 503 `host_memory` past the floor. The doctor reports the same
/// figures; the serve consults the check before the container starts. The
/// floor weighs nothing when the configuration names no NPU models, sets
/// the floor to 0, or the host memory does not read.
///
/// # Arguments
///
/// * `config` — the configuration the serve runs with.
/// * `main` — the big model the serve loads.
///
/// # Errors
///
/// Returns an error when the models that would load cross the floor: the
/// refusal names each model that crosses and the figures.
pub fn check_serve_floor(config: &Config, main: Resident) -> AppResult<()> {
    if var("XENON_SKIP_PREFLIGHT").unwrap_or_default() == "1" {
        return Ok(());
    }
    if config.halogen_npu_host_floor_gib == Some(0) {
        return Ok(());
    }
    let items = resident_set(config, Some(main));
    if items.is_empty() {
        return Ok(());
    }
    let floor = floor_gib(config);
    let free = gibibytes_f64(memory().available);
    if free <= 0.0 {
        return Ok(());
    }
    if let Some(overrun) = floor_overrun(&items, floor, free) {
        return Err(AppError::Generic {
            message: overrun.refusal()
        });
    }
    Ok(())
}

/// The big model of a stock serve, from its catalog page.
#[must_use]
pub fn stock_resident(model: ModelKey) -> Option<Resident> {
    info(model.as_str()).map(|entry| Resident {
        name: model.as_str().to_string(),
        gib:  entry.gib
    })
}

/// The big model of an added serve: the weights the repository publishes.
#[must_use]
pub fn added_resident(entry: &LocalModel) -> Resident {
    Resident {
        name: entry.model.key.clone(),
        gib:  gibibytes_f64(entry.model.total_bytes())
    }
}

/// The NPU models the start names sit on the disk before the engine looks.
///
/// # Errors
///
/// Returns an error when the configuration names NPU models whose folders
/// the NPU weights directory does not hold, or holds empty.
pub fn check_npu_weights(config: &Config) -> AppResult<()> {
    if var("XENON_SKIP_PREFLIGHT").unwrap_or_default() == "1" {
        return Ok(());
    }
    let Some(named) = npu_models(config) else {
        return Ok(());
    };
    let ids: Vec<String> = named
        .split(',')
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(String::from)
        .collect();
    let dir = npu_dir();
    let missing = missing_npu_ids(&ids, &dir);
    if missing.is_empty() {
        return Ok(());
    }
    let missing_list = missing.join(", ");
    Err(AppError::Generic {
        message: format!(
            "HALOGEN_NPU_MODELS names NPU models the disk does not hold in {}: {missing_list}. \
             Fetch them: xenon npu fetch {missing_list} — or take them out of HALOGEN_NPU_MODELS.",
            dir.display()
        )
    })
}

/// The ids whose folders the directory does not hold, or holds empty.
fn missing_npu_ids(ids: &[String], dir: &Path) -> Vec<String> {
    ids.iter()
        .filter(|id| {
            dir.join(id)
                .read_dir()
                .map_or(true, |mut entries| entries.next().is_none())
        })
        .cloned()
        .collect()
}

const fn min_free_mem_gib_for_model(model: ModelKey) -> u64 {
    match model {
        ModelKey::Inkling | ModelKey::Flint => 8,
        ModelKey::Qwen | ModelKey::Qwen27B => 16,
        ModelKey::Qwen4_35B => 32
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, write};

    use tempfile::TempDir;

    use super::{ModelKey, min_free_mem_gib_for_model, missing_npu_ids};

    #[test]
    fn test_min_free_mem() {
        assert_eq!(min_free_mem_gib_for_model(ModelKey::Qwen), 16);
        assert_eq!(min_free_mem_gib_for_model(ModelKey::Qwen27B), 16);
        assert_eq!(min_free_mem_gib_for_model(ModelKey::Qwen4_35B), 32);
        assert_eq!(min_free_mem_gib_for_model(ModelKey::Inkling), 8);
        assert_eq!(min_free_mem_gib_for_model(ModelKey::Flint), 8);
    }

    #[test]
    fn a_folder_with_no_files_counts_as_missing() {
        let dir = TempDir::new().unwrap();
        create_dir_all(dir.path().join("present")).unwrap();
        write(dir.path().join("present/weights.hgn"), b"weights").unwrap();
        create_dir_all(dir.path().join("empty")).unwrap();
        let ids = vec![
            "present".to_string(),
            "empty".to_string(),
            "absent".to_string(),
        ];
        assert_eq!(missing_npu_ids(&ids, dir.path()), vec!["empty", "absent"]);
    }

    #[test]
    fn an_empty_id_list_misses_nothing() {
        let dir = TempDir::new().unwrap();
        assert_eq!(missing_npu_ids(&[], dir.path()), [] as [String; 0]);
    }
}
