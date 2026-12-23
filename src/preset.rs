// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Per-model presets: a named set of settings applied on the next start.
//!
//! A preset names the big model and its memory shape (context, KV pool,
//! slots, `MAX_TOK`, the answer-changing opt-ins) and the NPU models served
//! beside it. Applying a preset means the next `model use` or `restart`
//! carries the settings; a running server never changes under the user.
//!
//! The precedence is the config one: the environment beats the preset, and
//! the preset beats the configuration file. A one-off
//! `HALOGEN_REASONING_EFFORT=medium xenon model use` therefore keeps working
//! with a preset in place.

use std::{collections::BTreeMap, env::var, fs, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::{
    config::{
        Config, base_config_dir,
        fields::try_set_all,
        state::{read_state, write_state}
    },
    error::{AppError, AppResult},
    paths::write_private_atomic
};

/// The directory the preset files live in.
#[must_use]
pub fn presets_dir() -> PathBuf {
    base_config_dir().join("presets")
}

/// The file one preset is stored in.
#[must_use]
pub fn preset_path(name: &str) -> PathBuf {
    presets_dir().join(format!("{name}.toml"))
}

/// The state key the active preset name is stored under.
pub const ACTIVE_PRESET_KEY: &str = "ACTIVE_PRESET";

/// The big model and its memory shape.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSection {
    /// The registry key of the model, for example `qwen4-35b`.
    #[serde(default)]
    pub key:              String,
    /// A checkpoint path that overrides the registry default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint:       Option<String>,
    /// The context one request may use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ctx:              Option<u64>,
    /// The positions resident across all conversations; the memory knob.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kv_pool:          Option<u64>,
    /// The conversations generating at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kv_slots:         Option<u32>,
    /// The widest single prefill call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tok:          Option<u32>,
    /// The 8-bit KV cache; the answers can differ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kv8:              Option<bool>,
    /// The static `YaRN` factor for contexts past the native `262,144` on
    /// Flash-Next and 27B.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rope_yarn:        Option<u32>,
    /// The sparse-attention budget; the answers on long prompts can differ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indexer_budget:   Option<u32>,
    /// Whether the vision tower is served.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vision:           Option<bool>,
    /// The reasoning effort for a request that names none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>
}

/// The small models served beside the big one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpuSection {
    /// The NPU model names, as the server's `HALOGEN_NPU_MODELS` takes them.
    #[serde(default)]
    pub models: Vec<String>
}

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

/// A name error a preset operation carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    /// The name is empty.
    Empty,
    /// The name carries a character that does not belong in a file name.
    Character,
    /// The name is a reserved TOML or file-system spelling.
    Reserved
}

impl NameError {
    /// The sentence the CLI shows for the error.
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::Empty => "the preset name is empty",
            Self::Character => {
                "the preset name takes letters, digits, dots, dashes and underscores"
            }
            Self::Reserved => "this name is reserved"
        }
    }
}

/// Whether the name can be a preset file name.
///
/// # Errors
///
/// Returns an error when the name cannot be a preset file name.
pub fn valid_name(name: &str) -> Result<(), NameError> {
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if name == "." || name == ".." {
        return Err(NameError::Reserved);
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(NameError::Character);
    }
    Ok(())
}

/// Every preset on the machine, sorted by name.
///
/// A file that does not parse is reported as an error entry so a broken
/// preset is visible instead of silently missing.
#[must_use]
pub fn list() -> Vec<Result<(String, Preset), (String, String)>> {
    let Ok(entries) = fs::read_dir(presets_dir()) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if path.extension().is_some_and(|ext| ext != "toml") {
            continue;
        }
        match fs::read_to_string(&path)
            .map_err(|error| error.to_string())
            .and_then(|text| toml::from_str::<Preset>(&text).map_err(|error| error.to_string()))
        {
            Ok(preset) => found.push(Ok((stem.to_string(), preset))),
            Err(error) => found.push(Err((stem.to_string(), error)))
        }
    }
    found.sort_by_key(|entry| match entry {
        Ok((name, _)) | Err((name, _)) => name.clone()
    });
    found
}

/// Read one preset by name.
///
/// # Errors
///
/// Returns an error when the name is invalid, the file is missing or the
/// file does not parse.
pub fn load(name: &str) -> AppResult<Preset> {
    valid_name(name).map_err(|error| AppError::InvalidArgument {
        details: error.text().to_string()
    })?;
    load_at(&presets_dir(), name)
}

/// Read one preset from one directory.
///
/// Split from [`load`] so the resolution of the presets directory stays out
/// of the read logic, and tests can target a directory directly instead of
/// moving the process environment.
///
/// # Errors
///
/// Returns an error when the file is missing or does not parse.
pub fn load_at(dir: &std::path::Path, name: &str) -> AppResult<Preset> {
    let path = dir.join(format!("{name}.toml"));
    let text = fs::read_to_string(&path).map_err(|_| AppError::ConfigNotFound {
        path: path.display().to_string()
    })?;
    toml::from_str(&text).map_err(|error| AppError::ConfigInvalid {
        path:   path.display().to_string(),
        reason: error.to_string()
    })
}

/// Write one preset by name, creating the directory when needed.
///
/// # Errors
///
/// Returns an error when the name is invalid or the file cannot be written.
pub fn save(name: &str, preset: &Preset) -> AppResult<PathBuf> {
    valid_name(name).map_err(|error| AppError::InvalidArgument {
        details: error.text().to_string()
    })?;
    save_at(&presets_dir(), name, preset)
}

/// Write one preset into one directory.
///
/// Split from [`save`] for the same reason as [`load_at`].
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

/// Delete one preset by name.
///
/// # Errors
///
/// Returns an error when the name is invalid or the file cannot be removed.
pub fn delete(name: &str) -> AppResult<()> {
    valid_name(name).map_err(|error| AppError::InvalidArgument {
        details: error.text().to_string()
    })?;
    let path = preset_path(name);
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into())
    }
}

/// The name of the preset the next start applies.
#[must_use]
pub fn active() -> Option<String> {
    read_state(ACTIVE_PRESET_KEY).filter(|name| !name.is_empty())
}

/// Point the next start at a preset.
///
/// # Errors
///
/// Returns an error when the preset does not exist or the state cannot be
/// written.
pub fn set_active(name: &str) -> AppResult<()> {
    load(name)?;
    write_state(ACTIVE_PRESET_KEY, name)
}

/// Clear the active preset.
///
/// # Errors
///
/// Returns an error when the state cannot be written.
pub fn clear_active() -> AppResult<()> {
    write_state(ACTIVE_PRESET_KEY, "")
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

/// Apply the active preset for a model to the configuration.
///
/// The environment wins over the preset: a key the session explicitly sets
/// keeps its value. The configuration file always loses to the preset,
/// which is the point of having one.
///
/// # Arguments
///
/// * `config` — the loaded configuration, copied and amended.
/// * `model` — the registry key the start is about to run.
///
/// # Errors
///
/// Returns an error when the active preset does not parse or names a field
/// the configuration does not know.
pub fn overlay(config: &Config, model: &crate::registry::models::ModelKey) -> AppResult<Config> {
    overlay_named(config, model.as_str())
}

/// Apply the active preset to the configuration for one model, named the
/// way the commands name it: a registry key or the key of an added model.
///
/// # Errors
///
/// Returns an error when the active preset does not parse or names a field
/// the configuration does not know.
pub fn overlay_named(config: &Config, name: &str) -> AppResult<Config> {
    let Some(preset_name) = active() else {
        return Ok(config.clone());
    };
    let preset = load(&preset_name)?;
    let owned = preset_for_name(&preset, name);
    let mut effective = config.clone();
    for (key, value) in pairs(&owned) {
        let from_session = var(key).is_ok_and(|set| !set.trim().is_empty());
        if from_session {
            continue;
        }
        let source = format!("preset {preset_name}");
        let applied = try_set_all(&mut effective, key, &value, &source)?;
        if !applied {
            return Err(AppError::InvalidArgument {
                details: format!("{source}: the configuration knows no key {key}")
            });
        }
    }
    Ok(effective)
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

/// The preset the machine would apply at the next start, if any.
#[must_use]
pub fn active_summary() -> Option<(String, Preset)> {
    let name = active()?;
    load(&name).ok().map(|preset| (name, preset))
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

#[cfg(test)]
mod tests {
    use std::fs::remove_file;

    use super::*;

    fn sample() -> Preset {
        Preset {
            model:     ModelSection {
                key:              "qwen4-35b".to_string(),
                checkpoint:       None,
                ctx:              Some(1_048_576),
                kv_pool:          Some(2_097_152),
                kv_slots:         Some(32),
                max_tok:          Some(16_384),
                kv8:              Some(true),
                rope_yarn:        None,
                indexer_budget:   Some(4_096),
                vision:           Some(true),
                reasoning_effort: Some("high".to_string())
            },
            npu:       NpuSection {
                models: vec![
                    "decider-0.8b".to_string(),
                    "qwen3-embedding-0.6b".to_string(),
                    "qwen3-reranker-0.6b".to_string(),
                    "qwen3.5-2b".to_string(),
                ]
            },
            cache_dir: None
        }
    }

    #[test]
    fn names_reject_bad_characters() {
        assert!(matches!(
            valid_name("long/context"),
            Err(NameError::Character)
        ));
        assert!(matches!(valid_name(""), Err(NameError::Empty)));
        assert!(matches!(valid_name(".."), Err(NameError::Reserved)));
        assert!(valid_name("agent-1M_v2.1").is_ok());
    }

    #[test]
    fn a_preset_roundtrips_through_toml() {
        let text = toml::to_string_pretty(&sample()).unwrap_or_default();
        let parsed: Preset = toml::from_str(&text).unwrap_or_default();
        assert_eq!(parsed, sample());
    }

    #[test]
    fn pairs_carry_every_set_field() {
        let pairs = pairs(&sample());
        assert_eq!(pairs.len(), 9);
        assert!(pairs.contains(&("HALOGEN_CTX", "1048576".to_string())));
        assert!(pairs.contains(&("HALOGEN_KV8", "1".to_string())));
        assert!(pairs.contains(&("HALOGEN_VISION_TOWER", "1".to_string())));
        assert!(pairs.contains(&(
            "HALOGEN_NPU_MODELS",
            "decider-0.8b,qwen3-embedding-0.6b,qwen3-reranker-0.6b,qwen3.5-2b".to_string()
        )));
    }

    #[test]
    fn an_empty_preset_carries_no_pairs() {
        assert_eq!(pairs(&Preset::default()).len(), 0);
    }

    #[test]
    fn a_preset_for_another_model_keeps_only_the_npu_set() {
        let carried = preset_for_name(&sample(), "inkling");
        assert_eq!(carried.npu, sample().npu);
        assert_eq!(carried.model, ModelSection::default());
    }

    #[test]
    fn a_preset_for_its_own_model_carries_everything() {
        assert_eq!(preset_for_name(&sample(), "qwen4-35b"), sample());
    }

    #[test]
    fn a_preset_answers_to_an_added_model_key() {
        let mut preset = sample();
        preset.model.key = "swift-qwen4-35b-a3b-ht4-hgn".to_string();
        assert_eq!(
            preset_for_name(&preset, "swift-qwen4-35b-a3b-ht4-hgn"),
            preset
        );
        assert_eq!(
            preset_for_name(&preset, "qwen4-35b").model,
            ModelSection::default()
        );
    }

    #[test]
    fn display_strips_the_prefix() {
        let shown = display(&sample());
        assert_eq!(shown.get("CTX").map(String::as_str), Some("1048576"));
        assert_eq!(shown.get("KV_SLOTS").map(String::as_str), Some("32"));
    }

    #[test]
    fn storage_roundtrips_a_preset_in_a_directory() {
        let dir = tempfile::TempDir::new().expect("a directory of its own");
        let saved = save_at(dir.path(), "test-roundtrip", &sample()).unwrap_or_default();
        assert!(saved.exists());
        let loaded = load_at(dir.path(), "test-roundtrip").unwrap_or_default();
        assert_eq!(loaded, sample());
        let listed = list();
        assert!(
            listed
                .iter()
                .filter_map(|entry| entry.as_ref().ok())
                .all(|(name, _)| name != "test-roundtrip"),
            "the machine's presets stay untouched"
        );
        remove_file(&saved).unwrap_or_default();
        assert!(load_at(dir.path(), "test-roundtrip").is_err());
    }
}
