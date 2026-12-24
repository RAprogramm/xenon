// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The analyst classification: the strong chat model reads the upstream
//! list and answers with the category, the purpose, and the difference of
//! every model, as JSON.

mod entry;
mod refresh;
mod state;

pub use refresh::refresh;
#[cfg(test)]
pub use refresh::{merge, uncovered};
pub use state::{RefreshReport, Step, base, enabled, is_stale, refresh_if_stale};

#[cfg(test)]
mod tests {
    use super::entry::{AnalystEntry, apply_classes, parse_analyst};
    use crate::knowledge::upstream::UpstreamEntry;

    #[test]
    fn the_analyst_output_parses_with_fences_and_noise() {
        let answer = "Here you go:\n```json\n\
                      [{\"name\":\"d1-2b\",\"category\":\"vision\",\
                      \"purpose\":\"sees images\",\"difference\":\"new eyes\"}]\n\
                      ```\nThat is all.";
        let classes = parse_analyst(answer);
        assert_eq!(classes.len(), 1);
        assert_eq!(classes[0].category, "vision");
    }

    #[test]
    fn the_analyst_output_that_is_not_json_parses_empty() {
        assert!(parse_analyst("no array here").is_empty());
        assert!(parse_analyst("[broken").is_empty());
        assert!(parse_analyst("] reversed [").is_empty());
    }

    #[test]
    fn the_classes_land_in_the_entries() {
        let mut entries = vec![UpstreamEntry {
            name:        "lfm3-audio-2b".to_string(),
            repository:  "peonist-ai/halogen-npu-lfm3-audio-2b".to_string(),
            gib:         2.1,
            known:       false,
            category:    String::new(),
            purpose:     String::new(),
            difference:  String::new(),
            card:        String::new(),
            first_seen:  10,
            analyzed_at: 0
        }];
        let classes = vec![AnalystEntry {
            name:       "lfm3-audio-2b".to_string(),
            category:   " Audio ".to_string(),
            purpose:    " hears speech ".to_string(),
            difference: " complements qwen3-asr ".to_string()
        }];
        apply_classes(&mut entries, &classes, 20);
        assert_eq!(entries[0].category, "audio");
        assert_eq!(entries[0].purpose, "hears speech");
        assert_eq!(entries[0].difference, "complements qwen3-asr");
        assert_eq!(entries[0].analyzed_at, 20);
    }
}
