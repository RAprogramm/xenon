// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Pre-flight check before starting a model.

use std::{env::var, path::Path};

use crate::{
    config::Config,
    error::{AppError, AppResult},
    registry::{
        models::ModelKey,
        npu::{host_memory_gib, npu_dir, npu_models}
    }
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
    use std::fs::create_dir_all;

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
        std::fs::write(dir.path().join("present/weights.hgn"), b"weights").unwrap();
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
