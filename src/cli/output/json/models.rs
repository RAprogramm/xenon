// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The model documents: the list, the status, the detail, and the unused
//! report.
//!
//! The list items carry the same words the table prints — the size and the
//! details come from the table cells — so a script and the eye never read two
//! different facts.

use serde_json::{Value, json};

use super::{cut_fields, list_document, take_limit};
use crate::{
    models::{
        status::ModelStatus,
        table::{
            ModelDisplay, ModelGroup,
            cells::{details_text, size_text}
        },
        unused::{Reason, UnusedArtifact}
    },
    registry::ModelState,
    size::gibibytes
};

/// The document the `model list` command prints with `--json`.
///
/// The total counts every row the filter matched, before the limit cut the
/// items.
#[must_use]
pub fn model_list_document(
    models: &[ModelDisplay],
    limit: Option<usize>,
    selected: &[String]
) -> Value {
    let mut items: Vec<Value> = models.iter().map(model_item).collect();
    let total = items.len();
    cut_fields(&mut items, selected);
    let items = take_limit(items, limit);
    list_document(&items, total)
}

/// The document the remote catalog prints with `--json`: one item per name.
#[must_use]
pub fn name_list_document(names: &[String], limit: Option<usize>) -> Value {
    let items: Vec<Value> = names.iter().map(|name| json!(name)).collect();
    let total = items.len();
    let items = take_limit(items, limit);
    list_document(&items, total)
}

/// The document the `model status` command prints with `--json`.
#[must_use]
pub fn model_status_document(status: &ModelStatus) -> Value {
    json!({
        "running": status.running.map(|key| key.to_string()),
        "last_used": status.last_used.map(|key| key.to_string()),
        "freshness": status.freshness,
        "sidecars": status.sidecars,
        "npu_named": status.npu_named
    })
}

/// The facts the `model detail` document reports.
pub struct ModelDetail {
    /// The registry key of the model, for example `qwen4-35b`.
    pub key:           String,
    /// The label of the model, for example `Qwen4-35B-A3B`.
    pub label:         String,
    /// The state of the model on disk.
    pub state:         ModelState,
    /// Whether the server runs this model now.
    pub running:       bool,
    /// The directory the model's files live in.
    pub directory:     String,
    /// The version the settings pin for this model, when they pin one.
    pub version:       Option<String>,
    /// The context the model serves, in tokens, when it is known.
    pub context:       Option<u64>,
    /// The size on disk, in the words the table prints, when it is installed.
    pub size:          Option<String>,
    /// The estimated download size, when the model is not installed.
    pub download_size: Option<String>,
    /// The source repository, for example `huggingface.co/owner/repo`.
    pub source:        Option<String>,
    /// The NPU models the settings name, for the Qwen key; nothing for the
    /// others.
    pub npu_models:    Option<Vec<String>>
}

/// The document the `model detail` command prints with `--json`.
#[must_use]
pub fn model_detail_document(detail: &ModelDetail) -> Value {
    let status = if detail.running {
        "running"
    } else {
        match detail.state {
            ModelState::Complete => "installed",
            ModelState::Partial => "partial",
            ModelState::Missing => "not installed"
        }
    };
    json!({
        "key": detail.key,
        "label": detail.label,
        "status": status,
        "directory": detail.directory,
        "version": detail.version,
        "context": detail.context,
        "size": detail.size,
        "download_size": detail.download_size,
        "source": detail.source,
        "npu_models": detail.npu_models
    })
}

/// The document the `model unused` command prints with `--json`.
#[must_use]
pub fn unused_document(artifacts: &[UnusedArtifact], limit: Option<usize>) -> Value {
    let items: Vec<Value> = artifacts.iter().map(unused_item).collect();
    let total = items.len();
    let items = take_limit(items, limit);
    list_document(&items, total)
}

/// One model row as the list document carries it.
fn model_item(model: &ModelDisplay) -> Value {
    json!({
        "name": model.name,
        "group": group_text(model.group),
        "status": model_status(model),
        "last_used": model.last_used,
        "size": size_text(model),
        "location": location_text(model),
        "details": details_text(model)
    })
}

/// One unused artifact as the list document carries it.
fn unused_item(artifact: &UnusedArtifact) -> Value {
    json!({
        "path": artifact.path.display().to_string(),
        "bytes": artifact.bytes,
        "gib": gibibytes(artifact.bytes),
        "reason": reason_text(artifact.reason)
    })
}

/// The group of a row, in the words the document uses.
const fn group_text(group: ModelGroup) -> &'static str {
    match group {
        ModelGroup::GpuMain => "gpu",
        ModelGroup::GpuPreview => "preview",
        ModelGroup::NpuSidecar => "npu",
        ModelGroup::Local => "added"
    }
}

/// The state of a row, in the words the document uses.
const fn model_status(model: &ModelDisplay) -> &'static str {
    if model.running {
        "running"
    } else {
        match model.state {
            ModelState::Complete => "installed",
            ModelState::Partial => "partial",
            ModelState::Missing => "available"
        }
    }
}

/// Where a row lives: the full path when it is on disk, the full repository
/// address when it is not.
fn location_text(model: &ModelDisplay) -> String {
    if model.state.on_disk() {
        model.local_path.clone().unwrap_or_else(|| "—".to_string())
    } else {
        model.remote_url.clone()
    }
}

/// The reason of an artifact, in the words the document uses.
const fn reason_text(reason: Reason) -> &'static str {
    match reason {
        Reason::AnotherSize => "another_size",
        Reason::UnservedModel => "unserved_model",
        Reason::ConverterSource => "converter_source",
        Reason::EmptyFolder => "empty_folder",
        Reason::Unnamed => "unnamed"
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{group_text, model_list_document, name_list_document, reason_text};
    use crate::{
        models::{
            table::{ModelDisplay, ModelGroup},
            unused::Reason
        },
        registry::ModelState
    };

    /// A row that carries only what the document reads.
    fn row(name: &str, state: ModelState) -> ModelDisplay {
        ModelDisplay {
            name: name.to_string(),
            label: name.to_string(),
            group: ModelGroup::GpuMain,
            state,
            running: false,
            last_used: false,
            size: "1 GiB".to_string(),
            local_path: Some("/home/ra/models/x".to_string()),
            remote_url: "https://huggingface.co/owner/x".to_string(),
            image: None,
            context: None,
            description: String::new(),
            npu_info: None
        }
    }

    #[test]
    fn the_list_carries_items_and_the_total_before_the_limit() {
        let rows = vec![
            row("a", ModelState::Complete),
            row("b", ModelState::Missing),
        ];
        let document = model_list_document(&rows, Some(1), &[]);
        assert_eq!(document["total"], json!(2));
        assert_eq!(document["items"].as_array().map_or(0, Vec::len), 1);
    }

    #[test]
    fn the_name_list_counts_every_name() {
        let names = ["a".to_string(), "b".to_string()];
        let document = name_list_document(&names, None);
        assert_eq!(document, json!({ "items": ["a", "b"], "total": 2 }));
    }

    #[test]
    fn the_group_and_reason_words_are_the_document_ones() {
        assert_eq!(group_text(ModelGroup::NpuSidecar), "npu");
        assert_eq!(reason_text(Reason::AnotherSize), "another_size");
        assert_eq!(reason_text(Reason::Unnamed), "unnamed");
    }
}
