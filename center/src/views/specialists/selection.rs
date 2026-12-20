// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The NPU selection logic: the toggle rule a chip click applies, with
//! its speech-task exclusion.

use std::collections::HashSet;

use xenon::{fleet::FleetModel, model_catalog::Task};

/// The selection after one chip click: turning a model off drops it;
/// turning it on also drops the other variant of the same speech task,
/// the way ASR and TTS run one at a time.
#[must_use]
pub fn exclusion_toggle<S: std::hash::BuildHasher + Clone>(
    current: &HashSet<String, S>,
    id: &str,
    fleet: &[FleetModel]
) -> HashSet<String, S> {
    let mut next = (*current).clone();
    if !next.insert(id.to_string()) {
        next.remove(id);
        return next;
    }
    let Some(model) = fleet.iter().find(|candidate| candidate.name == id) else {
        return next;
    };
    let task = if model.serves(Task::SpeechToText) {
        Some(Task::SpeechToText)
    } else if model.serves(Task::TextToSpeech) {
        Some(Task::TextToSpeech)
    } else {
        None
    };
    if let Some(task) = task {
        next.retain(|name| {
            !fleet
                .iter()
                .any(|other| other.name == *name && other.name != id && other.serves(task))
        });
    }
    next
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use xenon::{
        fleet::{FleetModel, FleetState},
        model_catalog::{Device, Task}
    };

    use super::exclusion_toggle;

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
        ]
    }

    #[test]
    fn selecting_an_asr_model_drops_the_other_asr_variant() {
        let fleet = fleet();
        let current: HashSet<String> = HashSet::from(["qwen3-tts-0.6b-customvoice".to_string()]);
        let next = exclusion_toggle(&current, "qwen3-asr-0.6b", &fleet);
        assert!(next.contains("qwen3-asr-0.6b"));
        assert!(next.contains("qwen3-tts-0.6b-customvoice"));
        let both = exclusion_toggle(&next, "qwen3-asr-1.7b", &fleet);
        assert!(both.contains("qwen3-asr-1.7b"));
        assert!(!both.contains("qwen3-asr-0.6b"));
    }

    #[test]
    fn clicking_a_loaded_chip_turns_it_off() {
        let fleet = fleet();
        let current: HashSet<String> = HashSet::from(["qwen3-embedding-0.6b".to_string()]);
        let next = exclusion_toggle(&current, "qwen3-embedding-0.6b", &fleet);
        assert!(next.is_empty());
    }
}
