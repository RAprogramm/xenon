// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The four NPU presets: everything off, the voice pair, the RAG stack,
//! and everything but the largest ASR/TTS variant.

use std::collections::HashSet;

use xenon::{fleet::FleetModel, model_catalog, model_catalog::Task};

use crate::strings::{Locale, t_in};

/// The largest model of one task, when the fleet carries any. The «Всё»
/// preset skips it, the way the mockup skips the heavy ASR/TTS variant.
fn largest_of(fleet: &[FleetModel], task: Task) -> Option<String> {
    fleet
        .iter()
        .filter(|model| model.serves(task))
        .max_by(|a, b| {
            let size = |model: &&FleetModel| {
                model_catalog::info(&model.name).map_or(0.0, |info| info.gib)
            };
            size(a).total_cmp(&size(b))
        })
        .map(|model| model.name.clone())
}

/// The four presets: everything off, the voice pair, the RAG stack, and
/// everything but the largest ASR/TTS variant.
#[must_use]
pub fn presets(fleet: &[FleetModel], locale: Locale) -> Vec<(String, Vec<String>)> {
    let names: Vec<String> = fleet
        .iter()
        .filter(|model| model.device == xenon::model_catalog::Device::Npu)
        .map(|model| model.name.clone())
        .collect();
    let voice: Vec<String> = names
        .iter()
        .filter(|name| {
            model_catalog::info(name).is_some_and(|info| {
                info.serves(Task::SpeechToText) || info.serves(Task::TextToSpeech)
            })
        })
        .cloned()
        .collect();
    let rag: Vec<String> = names
        .iter()
        .filter(|name| {
            model_catalog::info(name).is_some_and(|info| {
                info.serves(Task::Embedding)
                    || info.serves(Task::Rerank)
                    || info.serves(Task::Moderation)
                    || info.serves(Task::Guard)
            })
        })
        .cloned()
        .collect();
    let heaviest: HashSet<String> = [Task::SpeechToText, Task::TextToSpeech]
        .iter()
        .filter_map(|task| largest_of(fleet, *task))
        .collect();
    let all: Vec<String> = names
        .iter()
        .filter(|name| !heaviest.contains(*name))
        .cloned()
        .collect();
    vec![
        (t_in("preset.off", locale), vec![]),
        (t_in("preset.voice", locale), voice),
        (t_in("preset.rag", locale), rag),
        (t_in("preset.all", locale), all),
    ]
}

#[cfg(test)]
mod tests {
    use xenon::{
        fleet::{FleetModel, FleetState},
        model_catalog::{Device, Task}
    };

    use super::presets;
    use crate::strings::Locale;

    fn fleet() -> Vec<FleetModel> {
        vec![
            FleetModel {
                name:   "qwen3-asr-0.6b".to_string(),
                label:  "qwen3-asr-0.6b".to_string(),
                tasks:  vec![Task::SpeechToText],
                device: Device::Npu,
                state:  FleetState::Installed,
                active: false
            },
            FleetModel {
                name:   "qwen3-asr-1.7b".to_string(),
                label:  "qwen3-asr-1.7b".to_string(),
                tasks:  vec![Task::SpeechToText],
                device: Device::Npu,
                state:  FleetState::Missing,
                active: false
            },
            FleetModel {
                name:   "qwen3-tts-0.6b-customvoice".to_string(),
                label:  "qwen3-tts-0.6b-customvoice".to_string(),
                tasks:  vec![Task::TextToSpeech],
                device: Device::Npu,
                state:  FleetState::Installed,
                active: false
            },
            FleetModel {
                name:   "qwen3-tts-1.7b-customvoice".to_string(),
                label:  "qwen3-tts-1.7b-customvoice".to_string(),
                tasks:  vec![Task::TextToSpeech],
                device: Device::Npu,
                state:  FleetState::Missing,
                active: false
            },
            FleetModel {
                name:   "qwen3-embedding-0.6b".to_string(),
                label:  "qwen3-embedding-0.6b".to_string(),
                tasks:  vec![Task::Embedding],
                device: Device::Npu,
                state:  FleetState::Installed,
                active: false
            },
            FleetModel {
                name:   "qwen3guard-gen-0.6b".to_string(),
                label:  "qwen3guard-gen-0.6b".to_string(),
                tasks:  vec![Task::Moderation],
                device: Device::Npu,
                state:  FleetState::Running,
                active: false
            },
            FleetModel {
                name:   "qwen3.5-2b".to_string(),
                label:  "qwen3.5-2b".to_string(),
                tasks:  vec![Task::Text],
                device: Device::Npu,
                state:  FleetState::Installed,
                active: false
            },
        ]
    }

    #[test]
    fn the_presets_split_voice_rag_and_everything_but_the_heaviest() {
        let presets = presets(&fleet(), Locale::Russian);
        assert_eq!(presets[0].1.len(), 0);
        assert_eq!(presets[1].0, "Голос");
        assert_eq!(presets[1].1.len(), 4);
        assert_eq!(presets[2].0, "RAG");
        assert_eq!(presets[2].1.len(), 2);
        let all = &presets[3].1;
        assert!(!all.contains(&"qwen3-asr-1.7b".to_string()));
        assert!(!all.contains(&"qwen3-tts-1.7b-customvoice".to_string()));
        assert!(all.contains(&"qwen3-asr-0.6b".to_string()));
    }
}
