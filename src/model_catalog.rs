// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The model catalog as data, keyed by the task a model serves.
//!
//! A model answers a task — the chat, images, speech in and out, decisions,
//! embeddings, reranking, moderation, a guard — and runs on a device, the
//! GPU checkpoint or the NPU. The task is the primary classification; the
//! device is a property. The task vocabulary is the shared one of
//! [`xenon_models::catalog::Task`], so the catalog, the MCP tools, and the
//! widgets name a task the same way. The facts come from the upstream
//! documentation: the model pages for the big checkpoints and `docs/NPU.md`
//! for the small ones.
//!
//! The rules the startup validation checks are task rules: one big model
//! runs at a time (structural — the engine loads one checkpoint), at most
//! one transcription model and at most one speaking model are served
//! (documented), and the rest coexist inside the memory budget.

use xenon_models::catalog::Task;

impl ModelEntry {
    /// Whether the model serves the task.
    #[must_use]
    pub fn serves(&self, task: Task) -> bool {
        self.tasks.contains(&task)
    }

    /// Whether the name is a path to a user-supplied checkpoint.
    #[must_use]
    pub const fn is_custom(&self) -> bool {
        self.repository.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalog_name_is_unique_across_both_devices() {
        let mut names: Vec<&str> = BIG_MODELS
            .iter()
            .chain(SMALL_MODELS.iter())
            .map(|entry| entry.name)
            .collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), BIG_MODELS.len() + SMALL_MODELS.len());
    }

    #[test]
    fn the_documented_pairs_carry_no_requirements() {
        for name in [
            "qwen3-asr-0.6b",
            "qwen3-asr-1.7b",
            "flux2-klein-4b",
            "qwen3.5-2b"
        ] {
            let entry = info(name).unwrap_or_else(|| panic!("{name} is in the catalog"));
            assert!(entry.requires.is_empty(), "{name} needs nothing");
        }
    }

    #[test]
    fn the_big_model_serves_text_and_images() {
        let qwen4 = info("qwen4-35b").unwrap_or_else(|| panic!("qwen4-35b is in the catalog"));
        assert!(qwen4.serves(Task::Chat) && qwen4.serves(Task::Image));
        let flash = info("qwen3.8").unwrap_or_else(|| panic!("qwen3.8 is in the catalog"));
        assert!(flash.serves(Task::Chat) && flash.serves(Task::Image));
    }

    #[test]
    fn a_set_without_rules_violates_nothing() {
        let models = vec![
            "decider-0.8b".to_string(),
            "qwen3-embedding-0.6b".to_string(),
            "qwen3-reranker-0.6b".to_string(),
            "qwen3.5-2b".to_string(),
        ];
        assert_eq!(rule_violations(&models).len(), 0);
    }

    #[test]
    fn two_speech_to_text_models_are_rejected() {
        let models = vec!["qwen3-asr-0.6b".to_string(), "qwen3-asr-1.7b".to_string()];
        assert!(rule_violations(&models).contains(&Rule::TwoSpeechToText));
    }

    #[test]
    fn two_text_to_speech_models_are_rejected() {
        let models = vec![
            "qwen3-tts-0.6b-customvoice".to_string(),
            "qwen3-tts-1.7b-customvoice".to_string(),
        ];
        assert!(rule_violations(&models).contains(&Rule::TwoTextToSpeech));
    }

    #[test]
    fn an_asr_beside_a_tts_is_fine() {
        let models = vec![
            "qwen3-asr-0.6b".to_string(),
            "qwen3-tts-0.6b-customvoice".to_string(),
        ];
        assert_eq!(rule_violations(&models).len(), 0);
    }

    #[test]
    fn a_reranker_without_its_embedder_is_flagged() {
        let models = vec!["qwen3-reranker-4b".to_string()];
        let violations = rule_violations(&models);
        assert!(matches!(
            violations.first(),
            Some(Rule::MissingDependency { model, requires })
                if model == "qwen3-reranker-4b" && requires == "qwen3-embedding-4b"
        ));
    }

    #[test]
    fn an_unknown_name_is_flagged() {
        let models = vec!["qwen-omni-ultra".to_string()];
        assert!(matches!(
            rule_violations(&models).first(),
            Some(Rule::Unknown(name)) if name == "qwen-omni-ultra"
        ));
    }

    #[test]
    fn a_duplicate_name_is_flagged() {
        let models = vec!["decider-0.8b".to_string(), "decider-0.8b".to_string()];
        assert!(rule_violations(&models).contains(&Rule::Duplicate("decider-0.8b".into())));
    }

    #[test]
    fn a_custom_path_is_never_unknown() {
        let models = vec!["/models/my-guard".to_string()];
        assert_eq!(rule_violations(&models).len(), 0);
    }

    #[test]
    fn memory_sums_known_models_and_counts_the_rest() {
        let models = vec![
            "decider-0.8b".to_string(),
            "qwen3.5-2b".to_string(),
            "/models/private".to_string(),
        ];
        let (total, unknown) = memory_gib(&models);
        assert!((total - 6.0).abs() < f64::EPSILON);
        assert_eq!(unknown, 1);
    }

    #[test]
    fn the_catalog_finds_both_devices_by_name() {
        assert!(info("qwen4-35b").is_some());
        assert!(info("flux2-klein-4b").is_some());
        assert!(info("no-such-model").is_none());
    }
}

mod entries;
mod rules;

pub use entries::{BIG_MODELS, ModelEntry, SMALL_MODELS, info, memory_gib};
pub use rules::{Device, Rule, is_custom_path, rule_violations};
