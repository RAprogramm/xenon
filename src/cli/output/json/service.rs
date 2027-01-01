// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The service documents: the search status, the versions report, and the
//! update report.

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

/// One component row of the update report.
///
/// Every cell of the row carries a value the machine or the upstream states,
/// never an empty string and never a verdict word: `current` the version or
/// the date the component carries now, `latest` the version or the date the
/// upstream publishes for it, `status` the comparison of the two columns. A
/// component reports the version it carries — the CLI, the engine — and a
/// model reports the date its own files carry in `current` and the date the
/// upstream publishes in `latest`, so both value columns read as dates for a
/// model row.
pub struct UpdateRow {
    /// The component the row names.
    pub component:  String,
    /// The version or the date the component carries now.
    pub current:    String,
    /// The newest version or the update date the upstream states.
    pub latest:     String,
    /// The comparison of the two columns, or the fact the report reads for
    /// the component when the columns match or one of them carries no value.
    pub status:     String,
    /// Whether the component carries an update to apply.
    pub up_to_date: bool
}

/// The document the `update` command prints with `--json`.
///
/// `updates_available` is true when any component carries an update to
/// apply — a newer Halogen Flash, a changed model, a stale CLI, or missing
/// NPU files. The command exits 0 when the document prints, updates or not:
/// the boolean, not the exit code, is the signal. `action_hints` carries
/// the resolve command of every finding that needs one — the ▲ lines the
/// text report prints under the table — and stays out of the document when
/// no finding needs a command. `checked` carries the date the report ran on,
/// the day the facts it compares were read.
///
/// # Arguments
///
/// * `rows` — every component row of the report, in table order.
/// * `hints` — the resolve lines the report collected, in collection order.
/// * `checked_at` — the `fetched_at` of the registry the report read.
#[must_use]
pub fn update_document(rows: &[UpdateRow], hints: &[String], checked_at: u64) -> Value {
    let mut document = json!({
        "updates_available": rows.iter().any(|row| !row.up_to_date),
        "components": rows
            .iter()
            .map(component_object)
            .collect::<Vec<_>>(),
        "checked": crate::time::short_date(checked_at).unwrap_or_default()
    });
    if !hints.is_empty() {
        document["action_hints"] = json!(hints);
    }
    document
}

/// One component row as a JSON object.
fn component_object(row: &UpdateRow) -> Value {
    json!({
        "component": row.component,
        "current": row.current,
        "latest": row.latest,
        "status": row.status
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        UpdateRow, VersionFacts, search_status_document, update_document, version_document
    };
    use crate::config::search::{SearchFacts, SearchState};

    /// The clock the date the document carries is read against.
    const CHECKED: u64 = 1_800_000_000;

    /// One component row of the shape the report builds.
    fn row(component: &str, status: &str, up_to_date: bool) -> UpdateRow {
        UpdateRow {
            component: component.to_string(),
            current: String::from("1.0.0"),
            latest: String::from("1.0.0"),
            status: status.to_string(),
            up_to_date
        }
    }

    #[test]
    fn the_update_document_signals_an_update() {
        let document = update_document(
            &[
                row("CLI", "up to date", true),
                row("Halogen Flash", "update available", false)
            ],
            &[],
            CHECKED
        );
        assert_eq!(document["updates_available"], json!(true));
        let components = document["components"]
            .as_array()
            .expect("the components are an array");
        assert_eq!(components.len(), 2);
        assert_eq!(components[0]["component"], json!("CLI"));
        assert_eq!(components[0]["status"], json!("up to date"));
        assert!(
            components[0].get("up_to_date").is_none(),
            "the verdict field stays out of the document"
        );
    }

    #[test]
    fn the_update_document_is_false_when_every_row_is_current() {
        let document = update_document(&[row("CLI", "up to date", true)], &[], CHECKED);
        assert_eq!(document["updates_available"], json!(false));
    }

    #[test]
    fn the_update_document_carries_the_action_hints() {
        let hints = [
            "The CLI is older than the last release. Run `xenon upgrade --cli`.".to_string(),
            "`qwen27b` is partial. Run `xenon model install qwen27b` to finish.".to_string()
        ];
        let document = update_document(&[row("CLI", "update available", false)], &hints, CHECKED);
        assert_eq!(
            document["action_hints"],
            json!(hints),
            "the resolve lines travel with the document: {document}"
        );
    }

    #[test]
    fn a_document_without_hints_carries_no_hints_field() {
        let document = update_document(&[row("CLI", "up to date", true)], &[], CHECKED);
        assert!(
            document.get("action_hints").is_none(),
            "the empty list stays out of the document: {document}"
        );
    }

    #[test]
    fn the_document_carries_the_date_the_facts_were_read() {
        let document = update_document(&[row("CLI", "up to date", true)], &[], CHECKED);
        assert_eq!(document["checked"], json!("2027-01-15"));
    }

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
