// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The JSON documents the `--json` mode prints: one builder per command,
//! and the cuts every list document shares.
//!
//! A list document carries `items` and the `total` before any limit, so a
//! consumer can tell a complete list from a cut one. The `--fields` cut
//! keeps only the named keys of every item, and an unknown field is
//! refused with the list of the valid ones.

mod commands;
mod machine;
mod models;
mod service;
mod settings;

pub use commands::find_document;
pub use machine::{doctor_document, system_document};
pub use models::{
    ModelDetail, model_detail_document, model_list_document, model_status_document,
    name_list_document, unused_document
};
use serde_json::{Value, json};
pub use service::{
    UpdateRow, VersionFacts, search_status_document, update_document, version_document
};
pub use settings::{
    ContextReport, config_context_document, config_get_document, config_list_document
};

use crate::{
    cli::report::print_json,
    error::{AppError, AppResult}
};

/// The fields a model list item carries, in the order they print.
pub const MODEL_LIST_FIELDS: &[&str] = &[
    "name",
    "group",
    "status",
    "last_used",
    "size",
    "location",
    "details"
];

/// The fields a config list item carries, in the order they print.
pub const CONFIG_LIST_FIELDS: &[&str] = &["key", "value"];

/// Check the requested fields against the fields a list carries.
///
/// The empty selection keeps every field; the named ones keep only the
/// names, in the order the items were built in.
///
/// # Errors
///
/// Returns an error naming the valid fields when one requested field is
/// unknown.
pub fn select_fields(valid: &[&str], requested: &[String]) -> AppResult<Vec<String>> {
    let mut unknown = Vec::new();
    for name in requested {
        let name = name.trim();
        if !valid.contains(&name) {
            unknown.push(name.to_string());
        }
    }
    if unknown.is_empty() {
        return Ok(requested
            .iter()
            .map(|name| name.trim().to_string())
            .collect());
    }
    let named = unknown
        .iter()
        .map(|field| format!("\"{field}\""))
        .collect::<Vec<_>>()
        .join(", ");
    Err(AppError::InvalidArgument {
        details: format!(
            "unknown field {named} — the valid fields: {}",
            valid.join(", ")
        )
    })
}

/// Cut every item down to the selected fields.
///
/// An item that is not an object — a bare name of the remote catalog —
/// passes through untouched.
fn cut_fields(items: &mut [Value], fields: &[String]) {
    if fields.is_empty() {
        return;
    }
    for item in items {
        if let Some(object) = item.as_object_mut() {
            object.retain(|key, _| fields.iter().any(|field| field == key));
        }
    }
}

/// Keep the first `limit` items of a list; the total still reports the whole.
fn take_limit(items: Vec<Value>, limit: Option<usize>) -> Vec<Value> {
    match limit {
        Some(count) => items.into_iter().take(count).collect(),
        None => items
    }
}

/// The list document: the items and the total before any limit.
fn list_document(items: &[Value], total: usize) -> Value {
    json!({ "items": items, "total": total })
}

/// Print one JSON document on stdout, or hand the failure back.
///
/// The failure travels to the caller instead of being printed here: one
/// failure leaves through `cli::report::fail`, which prints the error document
/// and returns the exit code of its class. A command therefore never prints
/// two documents for one run.
///
/// # Errors
///
/// Returns the error itself so the caller reports it and exits nonzero.
pub fn print_json_result(result: AppResult<Value>) -> AppResult<()> {
    match result {
        Ok(document) => print_json(&document),
        Err(error) => Err(error)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{MODEL_LIST_FIELDS, cut_fields, list_document, select_fields, take_limit};

    #[test]
    fn an_empty_selection_keeps_every_field() {
        let selected = select_fields(MODEL_LIST_FIELDS, &[]).expect("an empty selection");
        assert!(selected.is_empty(), "nothing was asked for: {selected:?}");
    }

    #[test]
    fn the_known_fields_pass_through_in_the_order_asked() {
        let asked = ["size", "name"].map(String::from);
        let selected = select_fields(MODEL_LIST_FIELDS, &asked).expect("the fields are known");
        assert_eq!(selected, vec!["size".to_string(), "name".to_string()]);
    }

    #[test]
    fn an_unknown_field_is_refused_with_the_valid_ones() {
        let asked = ["name", "bogus"].map(String::from);
        let error = select_fields(MODEL_LIST_FIELDS, &asked).expect_err("the field is unknown");
        let message = error.to_string();
        assert!(
            message.contains("bogus"),
            "the error names the field: {message}"
        );
        assert!(
            message.contains("name, group, status, last_used, size, location, details"),
            "the error lists the valid fields: {message}"
        );
    }

    #[test]
    fn the_cut_keeps_only_the_selected_keys() {
        let mut items = vec![json!({ "name": "qwen", "size": "1 GiB", "status": "installed" })];
        let fields = ["name", "size"].map(String::from);
        cut_fields(&mut items, &fields);
        assert_eq!(items, vec![json!({ "name": "qwen", "size": "1 GiB" })]);
    }

    #[test]
    fn the_cut_passes_a_bare_name_through() {
        let mut items = vec![json!("qwen")];
        cut_fields(&mut items, &["name".to_string()]);
        assert_eq!(items, vec![json!("qwen")]);
    }

    #[test]
    fn the_limit_cuts_the_items_and_keeps_the_total() {
        let items: Vec<serde_json::Value> = (0..5).map(|n| json!({ "n": n })).collect();
        let total = items.len();
        let cut = take_limit(items, Some(2));
        assert_eq!(cut.len(), 2);
        assert_eq!(list_document(&cut, total)["total"], json!(5));
    }
}
