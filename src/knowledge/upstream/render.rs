// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The readable research: the upstream facts and timestamps as markdown.

use super::UpstreamBase;

/// The readable research: every entry with its facts and timestamps.
pub(super) fn render(base: &UpstreamBase) -> String {
    use std::fmt::Write as _;
    let mut text = String::new();
    let _ = writeln!(
        text,
        "# Upstream — peonist-ai on Hugging Face\n\nFetched: {} ({})\n\nThe categories and purposes the analyst model wrote; the difference \
         notes compare against the models that ran when the entry appeared.\n",
        stamp(base.fetched_at),
        base.fetched_at
    );
    for entry in &base.entries {
        let state = if entry.known { "known" } else { "NEW" };
        let _ = writeln!(text, "\n## {} — {state}\n", entry.name);
        let _ = writeln!(text, "- repository: {}", entry.repository);
        let _ = writeln!(text, "- size: {:.1} GiB", entry.gib);
        if !entry.category.is_empty() {
            let _ = writeln!(text, "- category: {}", entry.category);
        }
        if !entry.purpose.is_empty() {
            let _ = writeln!(text, "- purpose: {}", entry.purpose);
        }
        if !entry.difference.is_empty() {
            let _ = writeln!(text, "- difference: {}", entry.difference);
        }
        if !entry.card.is_empty() {
            let _ = write!(text, "\n{}\n", entry.card.trim_end());
        }
        let _ = writeln!(
            text,
            "- first seen: {} ({})",
            stamp(entry.first_seen),
            entry.first_seen
        );
        if entry.analyzed_at > 0 {
            let _ = writeln!(
                text,
                "- analysis updated: {} ({})",
                stamp(entry.analyzed_at),
                entry.analyzed_at
            );
        }
    }
    text
}

/// The seconds since the epoch, as a readable stamp.
fn stamp(secs: u64) -> String {
    let seconds = i64::try_from(secs).unwrap_or(0);
    jiff::Timestamp::from_second(seconds).map_or_else(
        |_| "unknown".to_string(),
        |moment| moment.strftime("%Y-%m-%d %H:%M UTC").to_string()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knowledge::upstream::UpstreamEntry;

    #[test]
    fn the_research_file_carries_the_facts_and_stamps() {
        let base = UpstreamBase {
            fetched_at: 1_767_225_600,
            entries:    vec![UpstreamEntry {
                name:        "d1-2b".to_string(),
                repository:  "peonist-ai/halogen-npu-d1-2b".to_string(),
                gib:         1.9,
                known:       false,
                category:    "vision".to_string(),
                purpose:     "sees images".to_string(),
                difference:  "no current model sees".to_string(),
                card:        "# Halogen NPU D1\n\nSees images.".to_string(),
                first_seen:  1_767_225_600,
                analyzed_at: 1_767_225_600
            }]
        };
        let text = render(&base);
        assert!(text.contains("# Upstream — peonist-ai on Hugging Face"));
        assert!(text.contains("Fetched: "));
        assert!(text.contains("## d1-2b — NEW"));
        assert!(text.contains("- category: vision"));
        assert!(text.contains("- difference: no current model sees"));
        assert!(text.contains("- analysis updated: "));
        assert!(
            text.contains("Sees images."),
            "the model card rides the research file: {text}"
        );
    }
}
