// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The model catalog as data, keyed by the task a model serves.
//!
//! A model answers a task — text, images, speech to text, text to speech,
//! decisions, embeddings, reranking, moderation, document parsing — and runs
//! on a device, the GPU checkpoint or the NPU. The task is the primary
//! classification; the device is a property. The facts come from the
//! upstream documentation: the model pages for the big checkpoints and
//! `docs/NPU.md` for the small ones.
//!
//! The rules a preset must obey are task rules: one big model runs at a
//! time (structural — the engine loads one checkpoint), at most one
//! speech-to-text model and at most one text-to-speech model are served
//! (documented), and the rest coexist inside the memory budget.

/// The device a model runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    /// The big checkpoint, one at a time on the GPU.
    Gpu,
    /// The small model, beside the big one on the NPU.
    Npu
}

/// The task a model serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Task {
    /// Chat, completion and agent work.
    Text,
    /// Image understanding or generation.
    Image,
    /// A recording transcribed (`/v1/audio/transcriptions`).
    SpeechToText,
    /// Text spoken (`/v1/audio/speech`).
    TextToSpeech,
    /// A decision over text, pictures or video (`/v1/systemone`).
    Decision,
    /// Vectors for search (`/v1/embeddings`).
    Embedding,
    /// Documents scored against a query (`/v1/rerank`).
    Rerank,
    /// A prompt or reply judged (`/v1/moderations`).
    Moderation,
    /// A streaming guard beside a reply.
    Guard,
    /// A document page parsed (`/v1/chat/completions`).
    Ocr
}

/// One model the upstream catalog documents.
#[derive(Debug, Clone, Copy)]
pub struct ModelEntry {
    /// The name a request's `model` field carries, or the registry key for
    /// a big model.
    pub name:       &'static str,
    /// Every task the model serves.
    pub tasks:      &'static [Task],
    /// The device the model runs on.
    pub device:     Device,
    /// The host memory the model takes once in use, in GiB.
    pub gib:        f64,
    /// The models whose device files this one runs on.
    pub requires:   &'static [&'static str],
    /// The Hugging Face repository, empty for a user-supplied path.
    pub repository: &'static str
}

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

/// The big checkpoints, one of which runs at a time.
pub const BIG_MODELS: &[ModelEntry] = &[
    ModelEntry {
        name:       "qwen3.8",
        tasks:      &[Task::Text, Task::Image],
        device:     Device::Gpu,
        gib:        62.1,
        requires:   &[],
        repository: "peonist-ai/halogen-qwen3.8-flash-next"
    },
    ModelEntry {
        name:       "qwen27b",
        tasks:      &[Task::Text, Task::Image],
        device:     Device::Gpu,
        gib:        12.8,
        requires:   &[],
        repository: "peonist-ai/halogen-qwen3.8-27b"
    },
    ModelEntry {
        name:       "qwen4-35b",
        tasks:      &[Task::Text, Task::Image],
        device:     Device::Gpu,
        gib:        17.2,
        requires:   &[],
        repository: "peonist-ai/halogen-qwen4-35b-a3b-ht4"
    },
    ModelEntry {
        name:       "inkling",
        tasks:      &[Task::Text, Task::Image],
        device:     Device::Gpu,
        gib:        19.0,
        requires:   &[],
        repository: "peonist-ai/halogen-inkling-2-mini"
    },
    ModelEntry {
        name:       "flint",
        tasks:      &[Task::Text],
        device:     Device::Gpu,
        gib:        25.0,
        requires:   &[],
        repository: ""
    }
];

/// The small models served beside the big one.
pub const SMALL_MODELS: &[ModelEntry] = &[
    ModelEntry {
        name:       "decider-0.8b",
        tasks:      &[Task::Decision],
        device:     Device::Npu,
        gib:        2.6,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-decider-0.8b"
    },
    ModelEntry {
        name:       "decider-4b",
        tasks:      &[Task::Decision],
        device:     Device::Npu,
        gib:        5.5,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-decider-4b"
    },
    ModelEntry {
        name:       "d3-lite",
        tasks:      &[Task::Decision, Task::Image],
        device:     Device::Npu,
        gib:        2.4,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-d3-lite"
    },
    ModelEntry {
        name:       "d3-nano",
        tasks:      &[Task::Decision, Task::Image],
        device:     Device::Npu,
        gib:        2.9,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-d3-nano"
    },
    ModelEntry {
        name:       "qwen3-embedding-0.6b",
        tasks:      &[Task::Embedding],
        device:     Device::Npu,
        gib:        0.8,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-qwen3-embedding-0.6b"
    },
    ModelEntry {
        name:       "qwen3-embedding-4b",
        tasks:      &[Task::Embedding],
        device:     Device::Npu,
        gib:        4.6,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-qwen3-embedding-4b"
    },
    ModelEntry {
        name:       "embeddinggemma-2",
        tasks:      &[Task::Embedding, Task::Image, Task::SpeechToText],
        device:     Device::Npu,
        gib:        1.1,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-embeddinggemma-2"
    },
    ModelEntry {
        name:       "wemm-embedding-4b",
        tasks:      &[Task::Embedding, Task::Image],
        device:     Device::Npu,
        gib:        5.7,
        requires:   &["decider-4b"],
        repository: "peonist-ai/halogen-npu-wemm-embedding-4b"
    },
    ModelEntry {
        name:       "qwen3-reranker-0.6b",
        tasks:      &[Task::Rerank],
        device:     Device::Npu,
        gib:        0.8,
        requires:   &["qwen3-embedding-0.6b"],
        repository: "peonist-ai/halogen-npu-qwen3-reranker-0.6b"
    },
    ModelEntry {
        name:       "qwen3-reranker-4b",
        tasks:      &[Task::Rerank],
        device:     Device::Npu,
        gib:        4.5,
        requires:   &["qwen3-embedding-4b"],
        repository: "peonist-ai/halogen-npu-qwen3-reranker-4b"
    },
    ModelEntry {
        name:       "qwen3guard-gen-0.6b",
        tasks:      &[Task::Moderation],
        device:     Device::Npu,
        gib:        0.8,
        requires:   &["qwen3-embedding-0.6b"],
        repository: "peonist-ai/halogen-npu-qwen3guard-gen-0.6b"
    },
    ModelEntry {
        name:       "qwen3guard-stream-0.6b",
        tasks:      &[Task::Guard],
        device:     Device::Npu,
        gib:        0.8,
        requires:   &["qwen3-embedding-0.6b"],
        repository: "peonist-ai/halogen-npu-qwen3guard-stream-0.6b"
    },
    ModelEntry {
        name:       "halogen-spotter-0.6b",
        tasks:      &[Task::Guard],
        device:     Device::Npu,
        gib:        0.8,
        requires:   &["qwen3-embedding-0.6b"],
        repository: "peonist-ai/halogen-spotter-0.6b"
    },
    ModelEntry {
        name:       "qwen3.5-2b",
        tasks:      &[Task::Text],
        device:     Device::Npu,
        gib:        3.4,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-qwen3.5-2b"
    },
    ModelEntry {
        name:       "flux2-klein-4b",
        tasks:      &[Task::Image],
        device:     Device::Npu,
        gib:        7.6,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-flux2-klein-4b"
    },
    ModelEntry {
        name:       "qwen3-asr-0.6b",
        tasks:      &[Task::SpeechToText],
        device:     Device::Npu,
        gib:        1.5,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-qwen3-asr-0.6b"
    },
    ModelEntry {
        name:       "qwen3-asr-1.7b",
        tasks:      &[Task::SpeechToText],
        device:     Device::Npu,
        gib:        3.8,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-qwen3-asr-1.7b"
    },
    ModelEntry {
        name:       "qwen3-tts-0.6b-customvoice",
        tasks:      &[Task::TextToSpeech],
        device:     Device::Npu,
        gib:        3.3,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-qwen3-tts-0.6b-customvoice"
    },
    ModelEntry {
        name:       "qwen3-tts-1.7b-customvoice",
        tasks:      &[Task::TextToSpeech],
        device:     Device::Npu,
        gib:        7.2,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-qwen3-tts-1.7b-customvoice"
    },
    ModelEntry {
        name:       "lfm3-1.7b",
        tasks:      &[Task::Text],
        device:     Device::Npu,
        gib:        0.4,
        requires:   &[],
        repository: ""
    }
];

/// The catalog entry for one model name, big or small.
#[must_use]
pub fn info(name: &str) -> Option<&'static ModelEntry> {
    BIG_MODELS
        .iter()
        .chain(SMALL_MODELS.iter())
        .find(|entry| entry.name == name)
}

/// Whether the name is a path to a user-supplied checkpoint.
#[must_use]
pub fn is_custom_path(name: &str) -> bool {
    name.starts_with('/')
}

/// One violation a named model set carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rule {
    /// The name is neither a catalog model nor a path.
    Unknown(String),
    /// The same model is named twice.
    Duplicate(String),
    /// Two models that transcribe speech are named; the upstream serves one
    /// at a time.
    TwoSpeechToText,
    /// Two models that speak are named; the upstream serves one at a time.
    TwoTextToSpeech,
    /// The model runs on device files of a model the set does not name.
    MissingDependency {
        /// The model that needs its partner.
        model:    String,
        /// The partner the set has to name.
        requires: String
    }
}

/// The rules the named set breaks, in a stable order.
///
/// The set is the NPU list of a preset; the big model is checked apart, as
/// the one slot the server fills.
#[must_use]
pub fn rule_violations(models: &[String]) -> Vec<Rule> {
    let mut violations = Vec::new();
    let mut seen = Vec::new();
    for name in models {
        if is_custom_path(name) {
            continue;
        }
        let Some(entry) = info(name) else {
            violations.push(Rule::Unknown(name.clone()));
            continue;
        };
        if seen.contains(&entry.name) {
            violations.push(Rule::Duplicate(name.clone()));
        }
        seen.push(entry.name);
    }
    let transcribers = models
        .iter()
        .filter(|name| info(name).is_some_and(|entry| entry.serves(Task::SpeechToText)));
    if transcribers.count() > 1 {
        violations.push(Rule::TwoSpeechToText);
    }
    let talkers = models
        .iter()
        .filter(|name| info(name).is_some_and(|entry| entry.serves(Task::TextToSpeech)));
    if talkers.count() > 1 {
        violations.push(Rule::TwoTextToSpeech);
    }
    for name in models {
        let Some(entry) = info(name) else {
            continue;
        };
        for required in entry.requires {
            if !models.iter().any(|named| {
                info(named).is_some_and(|known| known.name == *required) || named == required
            }) {
                violations.push(Rule::MissingDependency {
                    model:    entry.name.to_string(),
                    requires: (*required).to_string()
                });
            }
        }
    }
    violations
}

/// The host memory the named set takes once in use, in GiB.
///
/// A user-supplied path has no size in the catalog, so it contributes its
/// share of the unknown and the caller treats the sum as a floor.
#[must_use]
pub fn memory_gib(models: &[String]) -> (f64, usize) {
    let mut total = 0.0;
    let mut unknown = 0;
    for name in models {
        match info(name) {
            Some(entry) => total += entry.gib,
            None => unknown += 1
        }
    }
    (total, unknown)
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
        assert!(qwen4.serves(Task::Text) && qwen4.serves(Task::Image));
        let flash = info("qwen3.8").unwrap_or_else(|| panic!("qwen3.8 is in the catalog"));
        assert!(flash.serves(Task::Text) && flash.serves(Task::Image));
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
