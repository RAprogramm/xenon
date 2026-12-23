// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The status document the widget timer writes and every surface reads.
//!
//! The document is a flat `KEY=value` file: it crosses the process border
//! as text, so the parser stays trivial and the fields stay optional — a
//! surface renders a dash for whatever the server did not answer.

use std::collections::HashMap;

/// The parsed status document.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatusDocument {
    values: HashMap<String, String>
}

impl StatusDocument {
    /// Parse a `KEY=value` document; unknown keys are kept, broken lines
    /// are skipped.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        Self {
            values: text
                .lines()
                .filter_map(|line| line.split_once('='))
                .map(|(key, value)| (key.trim().to_string(), value.trim().to_string()))
                .collect()
        }
    }

    /// The raw value of a key, empty when it is missing.
    #[must_use]
    pub fn get(&self, key: &str) -> &str {
        self.values.get(key).map_or("", String::as_str)
    }

    /// The number behind a key, `None` when it is missing or malformed.
    #[must_use]
    pub fn number(&self, key: &str) -> Option<f64> {
        self.get(key).parse().ok()
    }

    /// Whether the server runs (`RUNNING=1`).
    #[must_use]
    pub fn running(&self) -> bool {
        self.get("RUNNING") == "1"
    }

    /// When the document was written, in milliseconds since the epoch.
    #[must_use]
    pub fn updated_ms(&self) -> u64 {
        self.get("UPDATED_MS").parse().unwrap_or(0)
    }

    /// The decode speed of the last window.
    #[must_use]
    pub fn decode_window(&self) -> Option<f64> {
        self.number("DECODE_TOK_S")
    }

    /// The prefill speed of the last window.
    #[must_use]
    pub fn prompt_window(&self) -> Option<f64> {
        self.number("PROMPT_TOK_S")
    }

    /// The KV positions used and the pool size, as a 0..=1 share.
    #[must_use]
    pub fn kv_share(&self) -> Option<f64> {
        let used = self.number("KV_USED")?;
        let total = self.number("KV_TOTAL")?;
        (total > 0.0).then_some((used / total).clamp(0.0, 1.0))
    }

    /// The model id the server reports.
    #[must_use]
    pub fn model(&self) -> &str {
        self.get("MODEL")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "SCHEMA=1\nRUNNING=1\nMODEL=halogen-qwen4-35b-a3b\n\
                          DECODE_TOK_S=114.3\nKV_USED=1000\nKV_TOTAL=524288\n";

    #[test]
    fn the_document_parses_the_known_fields() {
        let status = StatusDocument::parse(SAMPLE);
        assert!(status.running());
        assert_eq!(status.model(), "halogen-qwen4-35b-a3b");
        assert!((status.decode_window().unwrap_or(0.0) - 114.3).abs() < 0.001);
    }

    #[test]
    fn a_missing_field_reads_as_empty() {
        let status = StatusDocument::parse("RUNNING=0");
        assert_eq!(status.model(), "");
        assert_eq!(status.number("KV_USED"), None);
        assert!(!status.running());
    }

    #[test]
    fn the_kv_share_stays_within_one() {
        let status = StatusDocument::parse("KV_USED=262144\nKV_TOTAL=524288\n");
        assert!((status.kv_share().unwrap_or(0.0) - 0.5).abs() < 0.001);
        let broken = StatusDocument::parse("KV_USED=1\nKV_TOTAL=0\n");
        assert_eq!(broken.kv_share(), None);
    }

    #[test]
    fn broken_lines_are_skipped() {
        let status = StatusDocument::parse("RUNNING=1\nthis is not a pair\nMODEL=x\n");
        assert!(status.running());
        assert_eq!(status.model(), "x");
    }
}
