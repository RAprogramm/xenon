// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The upstream research the learn command writes.
//!
//! Every run reads the official sources — the peonist-ai account on
//! Hugging Face and the NPU documentation page — and compares the result
//! with what the base already knows. New entries go to the strong enabled
//! chat model, which classifies them: the category, the purpose, and what
//! they change against the models that run now. The facts and the analysis land
//! in `upstream.md` with the timestamps of every update, and the machine
//! state in `upstream.json`. The official site is read into the same base
//! as `site.md` — patch notes, system requirements, measured numbers. The
//! `xenon update` table names what every new model is for, and the MCP
//! `docs` tool reads the same files.

use serde::{Deserialize, Serialize};

mod analyst;
mod render;

pub use analyst::{RefreshReport, Step, base, enabled, is_stale, refresh, refresh_if_stale};

use crate::{cli::output::warn, paths::write_atomic};

/// How long the upstream facts stay fresh, like the whole base.
pub(super) const UPSTREAM_TTL_SECS: u64 = 24 * 60 * 60;

/// The file the machine state lives in.
pub(super) const STATE_FILE: &str = "upstream.json";

/// The file the readable research lives in.
pub(super) const RESEARCH_FILE: &str = "upstream.md";

/// The file the official site copy lives in.
pub(super) const SITE_FILE: &str = "site.md";

/// One model the upstream serves, with what we learned about it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpstreamEntry {
    /// The name a request's `model` field carries.
    pub name:        String,
    /// The weights repository on Hugging Face.
    pub repository:  String,
    /// The disk size of the model's files, in GiB.
    pub gib:         f64,
    /// Whether the static catalog knew the model before this run.
    pub known:       bool,
    /// The task group the analyst put the model in.
    pub category:    String,
    /// One sentence on what the model is for.
    pub purpose:     String,
    /// One sentence on what the model changes against the models that run now.
    pub difference:  String,
    /// The model card the repository publishes, kept verbatim; empty when
    /// the repository carries none.
    #[serde(default)]
    pub card:        String,
    /// When the entry was first seen, in seconds since the epoch.
    pub first_seen:  u64,
    /// When the analysis was last written, in seconds since the epoch.
    pub analyzed_at: u64
}

/// The upstream state the last learn run stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct UpstreamBase {
    /// When the base was last refreshed, in seconds since the epoch.
    pub fetched_at: u64,
    /// Every model the upstream serves.
    pub entries:    Vec<UpstreamEntry>
}

/// Append a knowledge page to the manifest, so the docs tool serves it.
///
/// The read-modify-write pair runs under the manifest lock, like every other
/// writer of the base, and the atomic write keeps a concurrent reader from
/// seeing half of the JSON.
fn add_page(file: &str, title: &str) {
    let Ok(_lock) = super::lock_manifest(&super::manifest_path()) else {
        warn("The knowledge page did not reach the manifest.");
        return;
    };
    let mut manifest = super::manifest();
    if manifest.pages.iter().any(|page| page.file == file) {
        return;
    }
    manifest.pages.push(super::Page {
        title:  title.to_string(),
        url:    String::new(),
        file:   file.to_string(),
        sha256: String::new()
    });
    if write_atomic(
        &super::manifest_path(),
        &serde_json::to_string_pretty(&manifest).unwrap_or_default()
    )
    .is_err()
    {
        warn("The knowledge page did not reach the manifest.");
    }
}

/// The one-line note the update table shows for an unknown model.
#[must_use]
pub fn note(name: &str) -> Option<String> {
    let entry = base()
        .entries
        .into_iter()
        .find(|entry| entry.name == name)?;
    let category = if entry.category.is_empty() {
        "unclassified".to_string()
    } else {
        entry.category
    };
    let purpose = if entry.purpose.is_empty() {
        "run `xenon learn` with the server up to classify it".to_string()
    } else {
        entry.purpose
    };
    Some(format!("{category} — {purpose}"))
}

#[cfg(test)]
mod tests {
    use super::{
        analyst::{merge, uncovered},
        *
    };
    use crate::{config::Config, registry::upstream::UpstreamNpu};

    fn npu(name: &str, gib: f64, known: bool) -> UpstreamNpu {
        UpstreamNpu {
            name: name.to_string(),
            repository: format!("halogen-npu-{name}"),
            gib,
            known
        }
    }

    #[test]
    fn the_merge_keeps_first_seen_and_analysis() {
        let previous = UpstreamBase {
            fetched_at: 100,
            entries:    vec![UpstreamEntry {
                name:        "decider-0.8b".to_string(),
                repository:  "peonist-ai/halogen-npu-decider-0.8b".to_string(),
                gib:         0.9,
                known:       true,
                category:    "decide".to_string(),
                purpose:     "routes tasks".to_string(),
                difference:  String::new(),
                card:        String::new(),
                first_seen:  100,
                analyzed_at: 100
            }]
        };
        let live = vec![npu("decider-0.8b", 1.1, true), npu("d1-2b", 2.0, false)];
        let (entries, fresh) = merge(&previous, &live, 200);
        assert_eq!(fresh, vec!["d1-2b".to_string()]);
        let kept = entries
            .iter()
            .find(|entry| entry.name == "decider-0.8b")
            .unwrap();
        assert_eq!(kept.first_seen, 100);
        assert_eq!(kept.purpose, "routes tasks");
        assert_eq!(kept.gib, 1.1);
        let added = entries.iter().find(|entry| entry.name == "d1-2b").unwrap();
        assert_eq!(added.first_seen, 200);
        assert_eq!(added.category, "");
        assert_eq!(added.repository, "peonist-ai/halogen-npu-d1-2b");
    }

    fn bare_entry(name: &str) -> UpstreamEntry {
        UpstreamEntry {
            name:        name.to_string(),
            repository:  format!("peonist-ai/{name}"),
            gib:         1.9,
            known:       false,
            category:    String::new(),
            purpose:     String::new(),
            difference:  String::new(),
            card:        String::new(),
            first_seen:  0,
            analyzed_at: 0
        }
    }

    #[test]
    fn the_uncovered_filter_sees_past_the_npu_prefix() {
        let entries = vec![bare_entry("d1-2b"), bare_entry("halogen-spotter-0.6b")];
        let repos = vec![
            "peonist-ai/halogen-npu-d1-2b".to_string(),
            "peonist-ai/halogen-spotter-0.6b".to_string(),
            "peonist-ai/halogen-qwen3.8-27b-ht4".to_string(),
        ];
        let uncovered = uncovered(&repos, &entries);
        assert_eq!(uncovered, vec!["halogen-qwen3.8-27b-ht4".to_string()]);
    }

    #[test]
    fn a_stored_base_without_cards_still_loads() {
        let stored = r#"{"fetched_at":100,"entries":[{"name":"d1-2b","repository":"peonist-ai/halogen-npu-d1-2b","gib":1.9,"known":false,"category":"vision","purpose":"sees","difference":"","first_seen":100,"analyzed_at":100}]}"#;
        let base: UpstreamBase = serde_json::from_str(stored).expect("the old shape loads");
        assert_eq!(base.entries[0].card, "");
    }

    fn config_with(upstream: Option<bool>) -> Config {
        Config {
            learn_upstream: upstream,
            ..Config::default()
        }
    }

    #[test]
    fn the_enabled_flag_reads_the_setting() {
        assert!(!enabled(&config_with(Some(false))));
        assert!(enabled(&config_with(Some(true))));
        assert!(enabled(&config_with(None)));
    }

    #[tokio::test]
    async fn the_stale_refresh_stays_off_when_the_research_is_disabled() {
        let report = refresh_if_stale(&config_with(Some(false)), u64::MAX, None)
            .await
            .expect("a disabled research never fails");
        assert!(report.is_none(), "a disabled research reads nothing");
    }
}
