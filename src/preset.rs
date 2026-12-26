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

#[cfg(test)]
mod tests {
    use std::fs::{create_dir, remove_file};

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

    #[test]
    fn an_unreadable_preset_file_is_not_reported_as_missing() {
        let dir = tempfile::TempDir::new().expect("a directory of its own");
        create_dir(dir.path().join("broken.toml")).expect("a directory entry");
        let error = load_at(dir.path(), "broken").expect_err("an unreadable file fails the read");
        assert!(
            !matches!(error, crate::error::AppError::ConfigNotFound { .. }),
            "only a missing file reads as missing"
        );
    }
}

mod disk;
mod record;
mod sections;
mod store;

pub use disk::{NameError, load, save, set_active, valid_name};
pub use record::{Preset, display, load_at, pairs, preset_for_name, save_at};
pub use sections::{ModelSection, NpuSection};
pub use store::{
    ACTIVE_PRESET_KEY, active, active_summary, clear_active, list, overlay, overlay_named,
    preset_path, presets_dir
};
