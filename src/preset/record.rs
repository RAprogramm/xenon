// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The preset record: what it holds, how it reads and writes from disk, and
//! the lines it renders.

use std::{collections::BTreeMap, fs, path::PathBuf};

use serde::{Deserialize, Serialize};

use super::sections::{ModelSection, NpuSection};
use crate::{
    error::{AppError, AppResult},
    paths::write_private_atomic
};

/// The named preset.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preset {
    /// The section the settings are stored in.
    #[serde(default)]
    pub model:     ModelSection,
    /// The NPU section.
    #[serde(default)]
    pub npu:       NpuSection,
    /// The prompt-cache directory the server persists conversations into.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_dir: Option<String>
}

/// Read one preset from one directory.
///
/// Split from [`super::load`] so the resolution of the presets directory stays
/// out of the read logic, and tests can target a directory directly instead of
/// moving the process environment.
///
/// # Errors
///
/// Returns an error when the file is missing, unreadable, or does not parse.
pub fn load_at(dir: &std::path::Path, name: &str) -> AppResult<Preset> {
    let path = dir.join(format!("{name}.toml"));
    let text = fs::read_to_string(&path).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => AppError::ConfigNotFound {
            path: path.display().to_string()
        },
        _ => error.into()
    })?;
    toml::from_str(&text).map_err(|error| AppError::ConfigInvalid {
        path:   path.display().to_string(),
        reason: error.to_string()
    })
}

/// Write one preset into one directory.
///
/// Split from [`super::save`] for the same reason as [`load_at`].
///
/// # Errors
///
/// Returns an error when the file cannot be written.
pub fn save_at(dir: &std::path::Path, name: &str, preset: &Preset) -> AppResult<PathBuf> {
    let path = dir.join(format!("{name}.toml"));
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let body = toml::to_string_pretty(preset)?;
    write_private_atomic(&path, &body)?;
    Ok(path)
}

/// The key-value pairs a preset contributes, in its field order.
#[must_use]
pub fn pairs(preset: &Preset) -> Vec<(&'static str, String)> {
    let mut pairs = Vec::new();
    let model = &preset.model;
    if let Some(checkpoint) = &model.checkpoint {
        pairs.push(("HALOGEN_CHECKPOINT", checkpoint.clone()));
    }
    if let Some(ctx) = model.ctx {
        pairs.push(("HALOGEN_CTX", ctx.to_string()));
    }
    if let Some(pool) = model.kv_pool {
        pairs.push(("HALOGEN_KV_POOL_POSITIONS", pool.to_string()));
    }
    if let Some(slots) = model.kv_slots {
        pairs.push(("HALOGEN_KV_SLOTS", slots.to_string()));
    }
    if let Some(max_tok) = model.max_tok {
        pairs.push(("HALOGEN_MAX_TOK", max_tok.to_string()));
    }
    if let Some(kv8) = model.kv8 {
        pairs.push(("HALOGEN_KV8", u8::from(kv8).to_string()));
    }
    if let Some(yarn) = model.rope_yarn {
        pairs.push(("HALOGEN_ROPE_YARN", yarn.to_string()));
    }
    if let Some(budget) = model.indexer_budget {
        pairs.push(("HALOGEN_INDEXER_BUDGET", budget.to_string()));
    }
    if let Some(vision) = model.vision {
        pairs.push(("HALOGEN_VISION_TOWER", u8::from(vision).to_string()));
    }
    if let Some(effort) = &model.reasoning_effort {
        pairs.push(("HALOGEN_REASONING_EFFORT", effort.clone()));
    }
    if !preset.npu.models.is_empty() {
        pairs.push(("HALOGEN_NPU_MODELS", preset.npu.models.join(",")));
    }
    if let Some(dir) = &preset.cache_dir {
        pairs.push(("HALOGEN_CACHE_DIR", dir.clone()));
    }
    pairs
}

/// The preset as it applies to one model, named the way the commands name
/// it.
///
/// A preset is written for the model in its `model.key` — a registry key,
/// an alias of one, or the key of an added model. When the start is about to
/// run a different model, only the parts that are not tied to the checkpoint
/// carry over. Today that is the NPU set: the memory shape of a different
/// checkpoint would be nonsense.
#[must_use]
pub fn preset_for_name(preset: &Preset, name: &str) -> Preset {
    let matches = preset.model.key == name
        || preset
            .model
            .key
            .parse::<crate::registry::models::ModelKey>()
            .is_ok_and(|key| key.as_str() == name);
    if matches {
        return preset.clone();
    }
    Preset {
        model:     ModelSection::default(),
        npu:       NpuSection {
            models: preset.npu.models.clone()
        },
        cache_dir: preset.cache_dir.clone()
    }
}

/// The preset fields as a display map for the CLI.
#[must_use]
pub fn display(preset: &Preset) -> BTreeMap<&'static str, String> {
    pairs(preset)
        .into_iter()
        .map(|(key, value)| {
            let label = key.strip_prefix("HALOGEN_").unwrap_or(key);
            (label, value)
        })
        .collect()
}
