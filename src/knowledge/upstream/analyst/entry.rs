// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The answer of the analyst read back: the entry, the parse of the answer,
//! and the classes it puts on the models.

use serde::Deserialize;

#[cfg(test)]
use crate::knowledge::upstream::UpstreamEntry;

/// One classification the analyst model returned.
#[derive(Debug, Clone, Deserialize)]
pub struct AnalystEntry {
    pub name:       String,
    pub category:   String,
    pub purpose:    String,
    pub difference: String
}

/// Pull the JSON array out of the analyst answer, fences and prose aside.
pub fn parse_analyst(answer: &str) -> Vec<AnalystEntry> {
    let Some(start) = answer.find('[') else {
        return Vec::new();
    };
    let Some(end) = answer.rfind(']') else {
        return Vec::new();
    };
    if end < start {
        return Vec::new();
    }
    serde_json::from_str(&answer[start..=end]).unwrap_or_default()
}

/// Fold the analyst classifications into the entries, for the tests.
#[cfg(test)]
pub fn apply_classes(entries: &mut [UpstreamEntry], classes: &[AnalystEntry], now: u64) {
    for entry in entries.iter_mut() {
        let Some(class) = classes.iter().find(|class| class.name == entry.name) else {
            continue;
        };
        entry.category = class.category.trim().to_lowercase();
        entry.purpose = class.purpose.trim().to_string();
        entry.difference = class.difference.trim().to_string();
        entry.analyzed_at = now;
    }
}
