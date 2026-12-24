// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The walk of the report: the folder it reads and the artifacts it finds
//! under it.

use std::{
    fs::{metadata, read_dir},
    path::{Path, PathBuf}
};

use super::artifact::{Reason, UnusedArtifact};
use crate::{
    config::{Config, fields, state},
    error::{AppError, AppResult},
    registry::{
        model_dir,
        models::{MODEL_KEYS, ModelKey},
        size::dir_size_recursive
    },
    weights::{
        CHECKPOINT_FILE_HT43, CHECKPOINT_FILE_LEGACY, CHECKPOINT_FILE_V2, LEGACY_OVERLAY_FILE,
        SPEED_OVERLAY_FILE, VISION_FILE, quant_files_for_checkpoint, selected_checkpoint
    }
};

/// The folder name the small models keep the source they were converted from
/// in, beside the model the converter wrote.
pub const CONVERTER_SOURCE: &str = "hf";

/// The models folder the report reads: the parent of the folder the settings
/// name as the model folder.
///
/// Every model folder sits beside the one the settings name, so one setting
/// moves all of them.
#[must_use]
pub fn models_root(config: &Config) -> PathBuf {
    model_dir(ModelKey::Qwen, config)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("/"), Path::to_path_buf)
}

/// Collect every artifact under the models folder that this machine does not
/// use.
///
/// The settings name the model folder and the small models, the state file
/// names the model the machine used last, and the registry names the models it
/// knows. Whatever the three leave under the models folder is unused: a second
/// size of the model, a model nothing serves, the source a converter keeps
/// beside the model, or a folder that holds nothing.
///
/// # Arguments
///
/// * `config` — the settings the machine runs with.
/// * `state_file` — the file the machine state lives in.
///
/// # Errors
///
/// Returns an error when the models folder the settings name does not exist.
#[must_use = "the report is the answer; use the artifacts it names"]
pub fn collect(config: &Config, state_file: &Path) -> AppResult<Vec<UnusedArtifact>> {
    let root = models_root(config);
    if !root.is_dir() {
        return Err(AppError::WeightsDirMissing {
            path: root.display().to_string()
        });
    }
    let model_folder = model_dir(ModelKey::Qwen, config);
    let npu_folder = root.join("npu");
    let last_used = state::last_used_name_at(state_file);
    let mut found = Vec::new();
    let entries = read_dir(&root).map_err(AppError::from)?;
    for entry in entries.flatten() {
        let Some(name) = file_name(&entry) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path == model_folder {
            found.extend(unused_model_files(config, &root, &model_folder));
            continue;
        }
        if path == npu_folder {
            found.extend(unused_npu_models(config, &root, &npu_folder));
            continue;
        }
        if last_used.as_deref() == Some(name.as_str()) {
            continue;
        }
        found.push(UnusedArtifact {
            path:   relative_to(&root, &path),
            bytes:  bytes_of(&path),
            reason: reason_for(&path, &name)
        });
    }
    found.sort_by(|left, right| {
        right
            .bytes
            .cmp(&left.bytes)
            .then_with(|| left.path.cmp(&right.path))
    });
    Ok(found)
}

/// The name of a folder entry, when the file system spells it in text.
pub fn file_name(entry: &std::fs::DirEntry) -> Option<String> {
    entry.file_name().to_str().map(str::to_string)
}

/// The path of an artifact as the report prints it: under the models folder.
pub fn relative_to(root: &Path, path: &Path) -> PathBuf {
    path.strip_prefix(root).unwrap_or(path).to_path_buf()
}

/// The bytes an artifact takes on disk, counted as the files under it count.
pub fn bytes_of(path: &Path) -> u64 {
    if path.is_dir() {
        dir_size_recursive(path)
    } else {
        metadata(path).map_or(0, |meta| meta.len())
    }
}

/// Why an artifact the machine does not use sits where it does.
pub fn reason_for(path: &Path, name: &str) -> Reason {
    if bytes_of(path) == 0 {
        return Reason::EmptyFolder;
    }
    if MODEL_KEYS.iter().any(|key| key.as_str() == name) {
        Reason::UnservedModel
    } else {
        Reason::Unnamed
    }
}

/// The model files in the settings folder that the machine does not use.
///
/// The settings select one checkpoint; the lookup table it shares and the
/// vision file it asks for stay. Any other size of the model is a second copy
/// of it, and any other file the settings never name.
pub fn unused_model_files(config: &Config, root: &Path, folder: &Path) -> Vec<UnusedArtifact> {
    let selected = selected_checkpoint(config);
    let needed = quant_files_for_checkpoint(&selected);
    let named = setting_values(config);
    let mut found = Vec::new();
    let Ok(entries) = read_dir(folder) else {
        return found;
    };
    for entry in entries.flatten() {
        let Some(name) = file_name(&entry) else {
            continue;
        };
        if !has_model_extension(&entry) || needed.contains(&name) {
            continue;
        }
        if name == VISION_FILE && config.halogen_vision_tower == Some(true) {
            continue;
        }
        if named.iter().any(|value| value.contains(&name)) {
            continue;
        }
        let path = entry.path();
        found.push(UnusedArtifact {
            path:   relative_to(root, &path),
            bytes:  bytes_of(&path),
            reason: if is_model_size(&name) {
                Reason::AnotherSize
            } else {
                Reason::Unnamed
            }
        });
    }
    found
}

/// Whether an entry is a model file of the folder it sits in.
pub fn has_model_extension(entry: &std::fs::DirEntry) -> bool {
    entry
        .path()
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("hgn"))
}

/// Whether a file is one of the sizes of the model the release ships.
pub fn is_model_size(name: &str) -> bool {
    matches!(
        name,
        CHECKPOINT_FILE_V2
            | CHECKPOINT_FILE_HT43
            | CHECKPOINT_FILE_LEGACY
            | LEGACY_OVERLAY_FILE
            | SPEED_OVERLAY_FILE
    )
}

/// Every value the settings carry, in the words the settings file holds them.
///
/// A file a setting names is one the machine runs, so the report leaves it
/// out even when the name of the file is not one the model layer knows.
pub fn setting_values(config: &Config) -> Vec<String> {
    fields::all_keys()
        .into_iter()
        .filter_map(|key| fields::try_get_all(config, key))
        .collect()
}

/// The small models the settings do not name, and the source folders the ones
/// it does name keep beside the models.
pub fn unused_npu_models(config: &Config, root: &Path, folder: &Path) -> Vec<UnusedArtifact> {
    let wanted = config
        .halogen_npu_models
        .clone()
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect::<Vec<String>>();
    let mut found = Vec::new();
    let Ok(entries) = read_dir(folder) else {
        return found;
    };
    for entry in entries.flatten() {
        let Some(name) = file_name(&entry) else {
            continue;
        };
        let path = entry.path();
        if !wanted.contains(&name) {
            found.push(UnusedArtifact {
                path:   relative_to(root, &path),
                bytes:  bytes_of(&path),
                reason: Reason::Unnamed
            });
            continue;
        }
        let source = path.join(CONVERTER_SOURCE);
        if source.is_dir() {
            found.push(UnusedArtifact {
                path:   relative_to(root, &source),
                bytes:  bytes_of(&source),
                reason: Reason::ConverterSource
            });
        }
    }
    found
}
