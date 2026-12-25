// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The service documents: the search status and the versions report.

use serde_json::{Value, json};

use crate::config::search::{SearchFacts, SearchState};

/// The document the `search status` command prints with `--json`.
#[must_use]
pub fn search_status_document(facts: &SearchFacts) -> Value {
    let service = match facts.state {
        SearchState::Unsupported => "unsupported",
        SearchState::Running => "running",
        SearchState::Stopped => "stopped",
        SearchState::NotSetUp => "not_set_up"
    };
    json!({
        "supported": facts.state != SearchState::Unsupported,
        "service": service,
        "configured": facts.configured,
        "engine_version": facts.engine_version
    })
}

/// The facts the versions document reports.
pub struct VersionFacts {
    /// The version of the CLI binary.
    pub cli_version:         String,
    /// Why the binary is out of date, when it is.
    pub cli_reason:          Option<String>,
    /// The version the running engine reports, when one runs.
    pub engine_running:      Option<String>,
    /// The image tag the settings pin, when one is pinned.
    pub engine_pinned:       Option<String>,
    /// The newest stable version the upstream cache holds.
    pub engine_upstream:     Option<String>,
    /// How long ago the update check ran, in minutes; none when it never ran.
    pub checked_minutes_ago: Option<u64>,
    /// The last successful upgrade, when one was recorded.
    pub last_upgrade:        Option<String>,
    /// How many NPU models the upstream cache lists.
    pub npu_catalog:         usize
}

/// The document the `version` command prints with `--json`.
#[must_use]
pub fn version_document(facts: &VersionFacts) -> Value {
    json!({
        "cli": {
            "version": facts.cli_version,
            "up_to_date": facts.cli_reason.is_none(),
            "reason": facts.cli_reason
        },
        "engine": {
            "running": facts.engine_running,
            "pinned": facts.engine_pinned,
            "upstream": facts.engine_upstream
        },
        "update_checked_minutes_ago": facts.checked_minutes_ago,
        "last_upgrade": facts.last_upgrade,
        "npu_catalog": facts.npu_catalog
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{VersionFacts, search_status_document, version_document};
    use crate::config::search::{SearchFacts, SearchState};

    #[test]
    fn the_search_document_names_the_state() {
        let facts = SearchFacts {
            state:          SearchState::Stopped,
            configured:     true,
            engine_version: Some("1.2.3".to_string())
        };
        assert_eq!(
            search_status_document(&facts),
            json!({
                "supported": true,
                "service": "stopped",
                "configured": true,
                "engine_version": "1.2.3"
            })
        );
    }

    #[test]
    fn the_unsupported_search_is_reported_as_such() {
        let facts = SearchFacts {
            state:          SearchState::Unsupported,
            configured:     false,
            engine_version: None
        };
        let document = search_status_document(&facts);
        assert_eq!(document["supported"], json!(false));
        assert_eq!(document["service"], json!("unsupported"));
    }

    #[test]
    fn the_version_document_marks_a_stale_cli() {
        let facts = VersionFacts {
            cli_version:         "1.0.0".to_string(),
            cli_reason:          Some("the binary is older".to_string()),
            engine_running:      None,
            engine_pinned:       Some("v2".to_string()),
            engine_upstream:     Some("v3".to_string()),
            checked_minutes_ago: Some(5),
            last_upgrade:        None,
            npu_catalog:         4
        };
        let document = version_document(&facts);
        assert_eq!(document["cli"]["up_to_date"], json!(false));
        assert_eq!(document["cli"]["reason"], json!("the binary is older"));
        assert_eq!(document["engine"]["pinned"], json!("v2"));
        assert_eq!(document["update_checked_minutes_ago"], json!(5));
        assert_eq!(document["npu_catalog"], json!(4));
    }
}
