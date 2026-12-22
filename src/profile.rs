// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Per-model profiles: a named set of settings applied on the next start.
//!
//! A profile names the big model and its memory shape (context, KV pool,
//! slots, `MAX_TOK`, the answer-changing opt-ins) and the NPU models served
//! beside it. Applying a profile means the next `model use` or `restart`
//! carries the settings; a running server never changes under the user.
//!
//! The precedence is the config one: the environment beats the profile, and
//! the profile beats the configuration file. A one-off
//! `HALOGEN_REASONING_EFFORT=medium xenon model use` therefore keeps working
//! with a profile in place.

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

/// The directory the profile files live in.
#[must_use]
pub fn profiles_dir() -> PathBuf {
    base_config_dir().join("profiles")
}

/// The file one profile is stored in.
#[must_use]
pub fn profile_path(name: &str) -> PathBuf {
    profiles_dir().join(format!("{name}.toml"))
}

/// The state key the active profile name is stored under.
pub const ACTIVE_PROFILE_KEY: &str = "ACTIVE_PROFILE";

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

/// The named profile.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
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

/// A name error a profile operation carries.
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
            Self::Empty => "the profile name is empty",
            Self::Character => {
                "the profile name takes letters, digits, dots, dashes and underscores"
            }
            Self::Reserved => "this name is reserved"
        }
    }
}

/// Whether the name can be a profile file name.
///
/// # Errors
///
/// Returns an error when the name cannot be a profile file name.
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

/// Every profile on the machine, sorted by name.
///
/// A file that does not parse is reported as an error entry so a broken
/// profile is visible instead of silently missing.
#[must_use]
pub fn list() -> Vec<Result<(String, Profile), (String, String)>> {
    let Ok(entries) = fs::read_dir(profiles_dir()) else {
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
            .and_then(|text| toml::from_str::<Profile>(&text).map_err(|error| error.to_string()))
        {
            Ok(profile) => found.push(Ok((stem.to_string(), profile))),
            Err(error) => found.push(Err((stem.to_string(), error)))
        }
    }
    found.sort_by_key(|entry| match entry {
        Ok((name, _)) | Err((name, _)) => name.clone()
    });
    found
}

/// Read one profile by name.
///
/// # Errors
///
/// Returns an error when the name is invalid, the file is missing or the
/// file does not parse.
pub fn load(name: &str) -> AppResult<Profile> {
    valid_name(name).map_err(|error| AppError::InvalidArgument {
        details: error.text().to_string()
    })?;
    load_at(&profiles_dir(), name)
}

/// Read one profile from one directory.
///
/// Split from [`load`] so the resolution of the profiles directory stays out
/// of the read logic, and tests can target a directory directly instead of
/// moving the process environment.
///
/// # Errors
///
/// Returns an error when the file is missing or does not parse.
pub fn load_at(dir: &std::path::Path, name: &str) -> AppResult<Profile> {
    let path = dir.join(format!("{name}.toml"));
    let text = fs::read_to_string(&path).map_err(|_| AppError::ConfigNotFound {
        path: path.display().to_string()
    })?;
    toml::from_str(&text).map_err(|error| AppError::ConfigInvalid {
        path:   path.display().to_string(),
        reason: error.to_string()
    })
}

/// Write one profile by name, creating the directory when needed.
///
/// # Errors
///
/// Returns an error when the name is invalid or the file cannot be written.
pub fn save(name: &str, profile: &Profile) -> AppResult<PathBuf> {
    valid_name(name).map_err(|error| AppError::InvalidArgument {
        details: error.text().to_string()
    })?;
    save_at(&profiles_dir(), name, profile)
}

/// Write one profile into one directory.
///
/// Split from [`save`] for the same reason as [`load_at`].
///
/// # Errors
///
/// Returns an error when the file cannot be written.
pub fn save_at(dir: &std::path::Path, name: &str, profile: &Profile) -> AppResult<PathBuf> {
    let path = dir.join(format!("{name}.toml"));
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let body = toml::to_string_pretty(profile)?;
    write_private_atomic(&path, &body)?;
    Ok(path)
}

/// Delete one profile by name.
///
/// # Errors
///
/// Returns an error when the name is invalid or the file cannot be removed.
pub fn delete(name: &str) -> AppResult<()> {
    valid_name(name).map_err(|error| AppError::InvalidArgument {
        details: error.text().to_string()
    })?;
    let path = profile_path(name);
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into())
    }
}

/// The name of the profile the next start applies.
#[must_use]
pub fn active() -> Option<String> {
    read_state(ACTIVE_PROFILE_KEY).filter(|name| !name.is_empty())
}

/// Point the next start at a profile.
///
/// # Errors
///
/// Returns an error when the profile does not exist or the state cannot be
/// written.
pub fn set_active(name: &str) -> AppResult<()> {
    load(name)?;
    write_state(ACTIVE_PROFILE_KEY, name)
}

/// Clear the active profile.
///
/// # Errors
///
/// Returns an error when the state cannot be written.
pub fn clear_active() -> AppResult<()> {
    write_state(ACTIVE_PROFILE_KEY, "")
}

/// The key-value pairs a profile contributes, in its field order.
#[must_use]
pub fn pairs(profile: &Profile) -> Vec<(&'static str, String)> {
    let mut pairs = Vec::new();
    let model = &profile.model;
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
    if !profile.npu.models.is_empty() {
        pairs.push(("HALOGEN_NPU_MODELS", profile.npu.models.join(",")));
    }
    if let Some(dir) = &profile.cache_dir {
        pairs.push(("HALOGEN_CACHE_DIR", dir.clone()));
    }
    pairs
}

/// Apply the active profile for a model to the configuration.
///
/// The environment wins over the profile: a key the session explicitly sets
/// keeps its value. The configuration file always loses to the profile,
/// which is the point of having one.
///
/// # Arguments
///
/// * `config` — the loaded configuration, copied and amended.
/// * `model` — the registry key the start is about to run.
///
/// # Errors
///
/// Returns an error when the active profile does not parse or names a field
/// the configuration does not know.
pub fn overlay(config: &Config, model: &crate::registry::models::ModelKey) -> AppResult<Config> {
    overlay_named(config, model.as_str())
}

/// Apply the active profile to the configuration for one model, named the
/// way the commands name it: a registry key or the key of an added model.
///
/// # Errors
///
/// Returns an error when the active profile does not parse or names a field
/// the configuration does not know.
pub fn overlay_named(config: &Config, name: &str) -> AppResult<Config> {
    let Some(profile_name) = active() else {
        return Ok(config.clone());
    };
    let profile = load(&profile_name)?;
    let owned = profile_for_name(&profile, name);
    let mut effective = config.clone();
    for (key, value) in pairs(&owned) {
        let from_session = var(key).is_ok_and(|set| !set.trim().is_empty());
        if from_session {
            continue;
        }
        let source = format!("profile {profile_name}");
        let applied = try_set_all(&mut effective, key, &value, &source)?;
        if !applied {
            return Err(AppError::InvalidArgument {
                details: format!("{source}: the configuration knows no key {key}")
            });
        }
    }
    Ok(effective)
}

/// The profile as it applies to one model, named the way the commands name
/// it.
///
/// A profile is written for the model in its `model.key` — a registry key,
/// an alias of one, or the key of an added model. When the start is about to
/// run a different model, only the parts that are not tied to the checkpoint
/// carry over. Today that is the NPU set: the memory shape of a different
/// checkpoint would be nonsense.
#[must_use]
pub fn profile_for_name(profile: &Profile, name: &str) -> Profile {
    let matches = profile.model.key == name
        || profile
            .model
            .key
            .parse::<crate::registry::models::ModelKey>()
            .is_ok_and(|key| key.as_str() == name);
    if matches {
        return profile.clone();
    }
    Profile {
        model:     ModelSection::default(),
        npu:       NpuSection {
            models: profile.npu.models.clone()
        },
        cache_dir: profile.cache_dir.clone()
    }
}

/// The profile the machine would apply at the next start, if any.
#[must_use]
pub fn active_summary() -> Option<(String, Profile)> {
    let name = active()?;
    load(&name).ok().map(|profile| (name, profile))
}

/// The profile fields as a display map for the CLI.
#[must_use]
pub fn display(profile: &Profile) -> BTreeMap<&'static str, String> {
    pairs(profile)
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

    fn sample() -> Profile {
        Profile {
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
    fn a_profile_roundtrips_through_toml() {
        let text = toml::to_string_pretty(&sample()).unwrap_or_default();
        let parsed: Profile = toml::from_str(&text).unwrap_or_default();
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
    fn an_empty_profile_carries_no_pairs() {
        assert_eq!(pairs(&Profile::default()).len(), 0);
    }

    #[test]
    fn a_profile_for_another_model_keeps_only_the_npu_set() {
        let carried = profile_for_name(&sample(), "inkling");
        assert_eq!(carried.npu, sample().npu);
        assert_eq!(carried.model, ModelSection::default());
    }

    #[test]
    fn a_profile_for_its_own_model_carries_everything() {
        assert_eq!(profile_for_name(&sample(), "qwen4-35b"), sample());
    }

    #[test]
    fn a_profile_answers_to_an_added_model_key() {
        let mut profile = sample();
        profile.model.key = "swift-qwen4-35b-a3b-ht4-hgn".to_string();
        assert_eq!(
            profile_for_name(&profile, "swift-qwen4-35b-a3b-ht4-hgn"),
            profile
        );
        assert_eq!(profile_for_name(&profile, "qwen4-35b").model, ModelSection::default());
    }

    #[test]
    fn display_strips_the_prefix() {
        let shown = display(&sample());
        assert_eq!(shown.get("CTX").map(String::as_str), Some("1048576"));
        assert_eq!(shown.get("KV_SLOTS").map(String::as_str), Some("32"));
    }

    #[test]
    fn storage_roundtrips_a_profile_in_a_directory() {
        let dir = tempfile::TempDir::new().expect("a directory of its own");
        let saved = save_at(dir.path(), "test-roundtrip", &sample()).unwrap_or_default();
        assert!(saved.exists());
        let loaded = load_at(dir.path(), "test-roundtrip").unwrap_or_default();
        assert_eq!(loaded, sample());
        let listed = list();
        assert!(listed.is_empty(), "the machine's profiles stay untouched");
        remove_file(&saved).unwrap_or_default();
        assert!(load_at(dir.path(), "test-roundtrip").is_err());
    }
}
