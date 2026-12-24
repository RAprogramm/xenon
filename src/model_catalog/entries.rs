// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The models the catalog names, and the tasks each of them serves.

use xenon_models::catalog::Task;

use super::rules::Device;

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

/// The big checkpoints, one of which runs at a time.
pub const BIG_MODELS: &[ModelEntry] = &[
    ModelEntry {
        name:       "qwen3.8",
        tasks:      &[Task::Chat, Task::Image],
        device:     Device::Gpu,
        gib:        62.1,
        requires:   &[],
        repository: "peonist-ai/halogen-qwen3.8-flash-next"
    },
    ModelEntry {
        name:       "qwen27b",
        tasks:      &[Task::Chat, Task::Image],
        device:     Device::Gpu,
        gib:        12.8,
        requires:   &[],
        repository: "peonist-ai/halogen-qwen3.8-27b"
    },
    ModelEntry {
        name:       "qwen4-35b",
        tasks:      &[Task::Chat, Task::Image],
        device:     Device::Gpu,
        gib:        17.2,
        requires:   &[],
        repository: "peonist-ai/halogen-qwen4-35b-a3b-ht4"
    },
    ModelEntry {
        name:       "inkling",
        tasks:      &[Task::Chat, Task::Image],
        device:     Device::Gpu,
        gib:        19.0,
        requires:   &[],
        repository: "peonist-ai/halogen-inkling-2-mini"
    },
    ModelEntry {
        name:       "flint",
        tasks:      &[Task::Chat],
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
        tasks:      &[Task::Decide],
        device:     Device::Npu,
        gib:        2.6,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-decider-0.8b"
    },
    ModelEntry {
        name:       "decider-4b",
        tasks:      &[Task::Decide],
        device:     Device::Npu,
        gib:        5.5,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-decider-4b"
    },
    ModelEntry {
        name:       "d3-lite",
        tasks:      &[Task::Decide, Task::Image],
        device:     Device::Npu,
        gib:        2.4,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-d3-lite"
    },
    ModelEntry {
        name:       "d3-nano",
        tasks:      &[Task::Decide, Task::Image],
        device:     Device::Npu,
        gib:        2.9,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-d3-nano"
    },
    ModelEntry {
        name:       "qwen3-embedding-0.6b",
        tasks:      &[Task::Embed],
        device:     Device::Npu,
        gib:        0.8,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-qwen3-embedding-0.6b"
    },
    ModelEntry {
        name:       "qwen3-embedding-4b",
        tasks:      &[Task::Embed],
        device:     Device::Npu,
        gib:        4.6,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-qwen3-embedding-4b"
    },
    ModelEntry {
        name:       "embeddinggemma-2",
        tasks:      &[Task::Embed, Task::Image, Task::Transcribe],
        device:     Device::Npu,
        gib:        1.1,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-embeddinggemma-2"
    },
    ModelEntry {
        name:       "wemm-embedding-4b",
        tasks:      &[Task::Embed, Task::Image],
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
        tasks:      &[Task::Moderate],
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
        tasks:      &[Task::Generate],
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
        tasks:      &[Task::Transcribe],
        device:     Device::Npu,
        gib:        1.5,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-qwen3-asr-0.6b"
    },
    ModelEntry {
        name:       "qwen3-asr-1.7b",
        tasks:      &[Task::Transcribe],
        device:     Device::Npu,
        gib:        3.8,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-qwen3-asr-1.7b"
    },
    ModelEntry {
        name:       "qwen3-tts-0.6b-customvoice",
        tasks:      &[Task::Speak],
        device:     Device::Npu,
        gib:        3.3,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-qwen3-tts-0.6b-customvoice"
    },
    ModelEntry {
        name:       "qwen3-tts-1.7b-customvoice",
        tasks:      &[Task::Speak],
        device:     Device::Npu,
        gib:        7.2,
        requires:   &[],
        repository: "peonist-ai/halogen-npu-qwen3-tts-1.7b-customvoice"
    },
    ModelEntry {
        name:       "lfm3-1.7b",
        tasks:      &[Task::Generate],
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
