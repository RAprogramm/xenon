// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The rules a model set must obey, the device a model runs on, and the
//! custom path that names neither of them.

use xenon_models::catalog::Task;

use super::entries::info;

/// The device a model runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    /// The big checkpoint, one at a time on the GPU.
    Gpu,
    /// The small model, beside the big one on the NPU.
    Npu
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
/// The set is the NPU list the settings name; the big model is checked
/// apart, as the one slot the server fills.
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
        .filter(|name| info(name).is_some_and(|entry| entry.serves(Task::Transcribe)));
    if transcribers.count() > 1 {
        violations.push(Rule::TwoSpeechToText);
    }
    let talkers = models
        .iter()
        .filter(|name| info(name).is_some_and(|entry| entry.serves(Task::Speak)));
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
