// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The models of the machine, organized by the task each model serves.
//!
//! One entry answers three questions an agent asks before it calls a
//! specialized model: what the model does, when to pick it over the big
//! chat model, and which endpoint and model id serve the task. The table
//! is the single source for the MCP tools, the widgets and the desktop
//! application, so every surface describes the models the same way.

use serde::{Deserialize, Serialize};

/// The task a group of models serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Task {
    /// The main chat and agent work on the graphics processor.
    #[default]
    Chat,
    /// One-pass decisions with probabilities over named options.
    Decide,
    /// Texts as vectors, for search and similarity.
    Embed,
    /// Documents scored against a query.
    Rerank,
    /// Content labeled Safe, Unsafe, or Controversial.
    Moderate,
    /// A streaming guard beside a reply.
    Guard,
    /// Images rendered from a text prompt.
    Image,
    /// A recording turned into text.
    Transcribe,
    /// Text spoken as audio.
    Speak,
    /// Short text generation beside the big model.
    Generate
}

/// One model of the machine, with the task it serves.
#[derive(Debug, Clone, Copy)]
pub struct Model {
    /// The model id a request names.
    pub model:       &'static str,
    /// The task the model serves.
    pub task:        Task,
    /// The endpoint that serves the task.
    pub endpoint:    &'static str,
    /// The size the model takes in memory, as the user reads it.
    pub size:        &'static str,
    /// Whether the model sits on the disk already.
    pub installed:   bool,
    /// What the model does, and when to pick it.
    pub description: &'static str
}

impl Task {
    /// The task as the catalogs name it.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Task::Chat => "chat",
            Task::Decide => "decision",
            Task::Embed => "embedding",
            Task::Rerank => "score",
            Task::Moderate => "moderation",
            Task::Guard => "guard",
            Task::Image => "image",
            Task::Transcribe => "transcribe",
            Task::Speak => "speak",
            Task::Generate => "generate"
        }
    }
}

impl Model {
    /// The endpoint address on the local server.
    #[must_use]
    pub fn address(&self, port: u16) -> String {
        format!("http://127.0.0.1:{port}{}", self.endpoint)
    }

    /// The task the entry serves, as the catalogs name it.
    #[must_use]
    pub const fn task_name(&self) -> &'static str {
        self.task.as_str()
    }
}

/// The models of the machine, in the order the tasks read.
pub const MODELS: &[Model] = &[
    Model {
        model:       "halogen-flash",
        task:        Task::Chat,
        endpoint:    "/v1/chat/completions",
        size:        "40 GiB",
        installed:   true,
        description: "The main model: deep chat, agents, tool calls, code; it reads images with its vision tower. Use it for everything a specialized model below does not cover; it is the default a request with no model name reaches, and the stable alias that follows the model in use."
    },
    Model {
        model:       "halogen-qwen4-35b-a3b",
        task:        Task::Chat,
        endpoint:    "/v1/chat/completions",
        size:        "17 GiB",
        installed:   true,
        description: "Qwen4-35B-A3B, the flagship on the GPU: a mixture of experts with about 3B active, image input and 262k of context."
    },
    Model {
        model:       "inkling",
        task:        Task::Chat,
        endpoint:    "/v1/chat/completions",
        size:        "19 GiB",
        installed:   true,
        description: "Inkling 2 Mini on the GPU: chat with image input, a preview model beside the flagship."
    },
    Model {
        model:       "decider-0.8b",
        task:        Task::Decide,
        endpoint:    "/v1/systemone",
        size:        "2 GiB",
        installed:   true,
        description: "One-pass decisions with a probability for every option (2 to 10 options, logprobs on request). Use for routing, classification, yes-or-no and scoring questions about a text — a request answers in tens of milliseconds where the big model would think for seconds."
    },
    Model {
        model:       "qwen3-embedding-0.6b",
        task:        Task::Embed,
        endpoint:    "/v1/embeddings",
        size:        "0.8 GiB",
        installed:   true,
        description: "Texts as 1024-dimension vectors for search, clustering and similarity. Queries carry the model's own Instruct line, documents do not."
    },
    Model {
        model:       "qwen3-reranker-0.6b",
        task:        Task::Rerank,
        endpoint:    "/v1/rerank",
        size:        "0.8 GiB",
        installed:   true,
        description: "Documents scored against a query, in the Cohere and Jina shape. Use to order search results or pick the passages that answer a question."
    },
    Model {
        model:       "qwen3guard-gen-0.6b",
        task:        Task::Moderate,
        endpoint:    "/v1/moderations",
        size:        "0.8 GiB",
        installed:   true,
        description: "Content labeled Safe, Unsafe, or Controversial with label probabilities, in the OpenAI moderations shape. Use to check a prompt or a reply before it reaches the user."
    },
    Model {
        model:       "qwen3guard-stream-0.6b",
        task:        Task::Guard,
        endpoint:    "/v1/chat/completions",
        size:        "0.8 GiB",
        installed:   true,
        description: "The streaming guard: a reply of the big model is labeled as it is written, a stretch at a time, when the request carries guard: true."
    },
    Model {
        model:       "halogen-spotter-0.6b",
        task:        Task::Guard,
        endpoint:    "/v1/moderations",
        size:        "0.8 GiB",
        installed:   true,
        description: "The agent guard: reads what the agent's tools return and flags an injection or a leaked secret. The engine fetches and serves it on the NPU on its own when the agent guard is on, beside the models the settings name."
    },
    Model {
        model:       "flux2-klein-4b",
        task:        Task::Image,
        endpoint:    "/v1/images/generations",
        size:        "7 GiB",
        installed:   true,
        description: "Images rendered from a text prompt, 256 to 1024 pixels, square or not; edits take up to four pictures. Use for icons, diagrams and illustrations — it is not a chat model, write a visual prompt."
    },
    Model {
        model:       "qwen3-asr-0.6b",
        task:        Task::Transcribe,
        endpoint:    "/v1/audio/transcriptions",
        size:        "1 GiB",
        installed:   true,
        description: "A WAV recording of up to 20 minutes turned into text, the language detected on its own. Use for meetings, voice notes and dictation."
    },
    Model {
        model:       "qwen3-tts-0.6b-customvoice",
        task:        Task::Speak,
        endpoint:    "/v1/audio/speech",
        size:        "3 GiB",
        installed:   true,
        description: "Text spoken as audio in one of nine preset voices, up to about two and a half minutes a call. Use to voice a reply or a phrase."
    },
    Model {
        model:       "qwen3.5-2b",
        task:        Task::Generate,
        endpoint:    "/v1/chat/completions",
        size:        "2 GiB",
        installed:   true,
        description: "Short generation beside the big model: summaries, rewrites, quick answers. Prompts up to 16,384 tokens."
    },
    Model {
        model:       "d3-lite",
        task:        Task::Decide,
        endpoint:    "/v1/systemone",
        size:        "2.4 GiB",
        installed:   false,
        description: "Decisions over 1 to 255 options, with a picture on request; not installed — `xenon upgrade --npu` fetches it."
    },
    Model {
        model:       "embeddinggemma-2",
        task:        Task::Embed,
        endpoint:    "/v1/embeddings",
        size:        "1.1 GiB",
        installed:   false,
        description: "Texts, pictures and sound clips in one 768-dimension space, so a text query finds a photo or a voice memo; not installed."
    },
    Model {
        model:       "qwen3-asr-1.7b",
        task:        Task::Transcribe,
        endpoint:    "/v1/audio/transcriptions",
        size:        "3.8 GiB",
        installed:   false,
        description: "The larger speech-to-text: more accurate on hard recordings; not installed."
    },
    Model {
        model:       "qwen3-tts-1.7b-customvoice",
        task:        Task::Speak,
        endpoint:    "/v1/audio/speech",
        size:        "7.2 GiB",
        installed:   false,
        description: "The larger text-to-speech: it accepts spoken-style instructions; not installed."
    },
    Model {
        model:       "qwen27b",
        task:        Task::Chat,
        endpoint:    "/v1/chat/completions",
        size:        "14 GiB",
        installed:   false,
        description: "Qwen3.8-27B on the GPU: a middle model between the models and the big one; not installed."
    },
    Model {
        model:       "flint",
        task:        Task::Chat,
        endpoint:    "/v1/chat/completions",
        size:        "23 GiB",
        installed:   false,
        description: "Flint preview, a 40B mixture-of-experts with about 2.5B active; not installed."
    }
];

/// The entries that serve one task.
#[must_use]
pub fn by_task(task: Task) -> Vec<&'static Model> {
    MODELS.iter().filter(|entry| entry.task == task).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_describes_itself() {
        for entry in MODELS {
            assert!(
                !entry.description.is_empty(),
                "{} has no description",
                entry.model
            );
            assert!(
                !entry.endpoint.starts_with("http"),
                "{} carries a full address",
                entry.model
            );
            assert!(
                entry.endpoint.starts_with('/'),
                "{} has no route",
                entry.model
            );
        }
    }

    #[test]
    fn the_names_are_unique() {
        let mut names: Vec<&str> = MODELS.iter().map(|entry| entry.model).collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count, "a model is listed twice");
    }

    #[test]
    fn the_main_model_row_names_the_image_input() {
        let main = MODELS
            .iter()
            .find(|entry| entry.model == "halogen-flash")
            .expect("the models carry the main model");
        assert_eq!(main.task, Task::Chat);
        assert!(
            main.description.contains("reads images") && main.description.contains("vision tower"),
            "the row names the vision the main model serves: {}",
            main.description
        );
    }

    #[test]
    fn every_task_has_a_serving_model() {
        for task in [
            Task::Chat,
            Task::Decide,
            Task::Embed,
            Task::Rerank,
            Task::Moderate,
            Task::Image,
            Task::Transcribe,
            Task::Speak,
            Task::Generate
        ] {
            assert!(!by_task(task).is_empty(), "the task {task:?} has no model");
        }
    }

    #[test]
    fn the_address_points_at_the_port() {
        let entry = &MODELS[0];
        assert_eq!(
            entry.address(8731),
            format!("http://127.0.0.1:8731{}", entry.endpoint)
        );
    }
}
