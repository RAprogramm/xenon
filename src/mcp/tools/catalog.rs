// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The model catalog and the raw route: the models of this machine by task,
//! and the one call that reaches any path of the API they serve.

use std::{env::temp_dir, fs::write};

use rmcp::model::{CallToolResult, ContentBlock};
use xenon_models::catalog::{MODELS, Task};

use crate::{
    config::Config,
    mcp::{RouteRequest, client::LocalServer, tool_error},
    registry::{dir_size_human, local::load},
    weights::{PackageKind, loom_package_dir, loom_package_kind, loom_package_name}
};

/// The models of this machine, by task, with the tool that serves each.
pub(super) fn models(local: &LocalServer, config: &Config) -> String {
    let mut lines = vec!["MODEL | TASK | TOOL | STATUS | SIZE | WHAT IT DOES".to_string()];
    if let Some(row) = package_row(config) {
        lines.push(row);
    }
    for entry in MODELS {
        let tool = match entry.task {
            Task::Chat => "the chat model itself",
            Task::Decide => "decide",
            Task::Embed => "embed",
            Task::Rerank => "rerank",
            Task::Moderate => "moderate",
            Task::Guard => "the route tool",
            Task::Image => "generate_image",
            Task::Transcribe => "transcribe",
            Task::Speak => "speak",
            Task::Generate => "the chat completions route, model=qwen3.5-2b"
        };
        let status = if entry.installed {
            "installed"
        } else {
            "not installed"
        };
        lines.push(format!(
            "{model} | {task} | {tool} | {status} | {size} | {what}",
            model = entry.model,
            task = entry.task_name(),
            size = entry.size,
            what = entry.description
        ));
    }
    for entry in load().unwrap_or_default() {
        let dir = entry.dir(config);
        let size = if entry.is_downloaded(config) {
            dir_size_human(&dir)
        } else {
            format!(
                "~{} GiB",
                crate::registry::gibibytes(entry.model.total_bytes())
            )
        };
        let status = if entry.is_downloaded(config) {
            "installed"
        } else {
            "not installed"
        };
        lines.push(format!(
            "{model} | {task} | the route tool | {status} | {size} | Added from {publisher} — {label}.",
            model = entry.model.key,
            task = entry.task.as_str(),
            size = size,
            publisher = entry.publisher(),
            label = entry.model.label
        ));
    }
    lines.push(String::new());
    lines.push(format!(
        "Every row is a thin wrapper over the OpenAI-shaped API at {}. The route \
         tool calls any of those paths directly — loops, batches and pipelines run \
         in your code, instead of one tool call at a time.",
        local.base_url()
    ));
    lines.join("\n")
}

/// The catalog row of the Loom program package the checkpoint names, when
/// it names one.
///
/// The row carries the kind the package's own manifest names and the tool
/// that serves it, so the package reads like every other model of the
/// table. An embedding package carries `not served`: Halogen Flash does
/// not serve embedding packages.
#[must_use]
fn package_row(config: &Config) -> Option<String> {
    let dir = loom_package_dir(config)?;
    let name = loom_package_name(config, &dir);
    let (task, tool, status, what) = match loom_package_kind(&dir) {
        Some(PackageKind::Text) => (
            "text",
            "the chat model itself",
            "served",
            "a text program — the chat routes answer it"
        ),
        Some(PackageKind::Speech) => (
            "speech",
            "speak",
            "served",
            "a speech program — the speak tool and POST /v1/audio/speech answer it"
        ),
        Some(PackageKind::Recognition) => (
            "recognition",
            "transcribe",
            "served",
            "a recognition program — the transcribe tool and \
             POST /v1/audio/transcriptions answer it"
        ),
        Some(PackageKind::Image) => (
            "image",
            "generate_image",
            "served",
            "an image program — the generate_image tool and \
             POST /v1/images/generations answer it"
        ),
        Some(PackageKind::Mesh) => (
            "mesh",
            "the route tool",
            "served",
            "a mesh program — POST /v1/3d/generations answers it"
        ),
        Some(PackageKind::Embedding) => (
            "embedding",
            "none",
            "not served",
            "an embedding program — Halogen Flash does not serve it"
        ),
        None => (
            "unknown",
            "the route tool",
            "served",
            "a program package whose manifest names no kind"
        )
    };
    Some(format!(
        "{name} | {task} | {tool} | {status} | — | Loom package at {} — {what}.",
        dir.display()
    ))
}

/// Call any route of the API with any JSON body, the way code calls it.
///
/// An audio answer never rides the context: the bytes land in a file of the
/// temp directory and the answer names its path.
pub(super) async fn route(
    local: &LocalServer,
    request: RouteRequest
) -> Result<CallToolResult, rmcp::ErrorData> {
    let path = request.path.trim();
    if !path.starts_with("/v1/") {
        return Ok(CallToolResult::success(vec![ContentBlock::text(format!(
            "`{path}` names no route of the API — a path starts with `/v1/`, \
             and the `models` tool names the routes the models serve."
        ))]));
    }
    let body = request.body.as_ref();
    let answer = local.route(path, body).await.map_err(|error| {
        tool_error(
            "the route could not be called",
            &error,
            &serde_json::json!({"path": path})
        )
    })?;
    let head = match &answer.content_type {
        Some(kind) => format!("HTTP {} ({kind})", answer.status),
        None => format!("HTTP {}", answer.status)
    };
    let kind = answer.content_type.as_deref().unwrap_or_default();
    if kind.starts_with("audio/") {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let ext = if kind.contains("wav") {
            "wav"
        } else if kind.contains("mpeg") {
            "mp3"
        } else {
            "bin"
        };
        let path = temp_dir().join(format!("xenon-route-{}-{nanos}.{ext}", std::process::id()));
        write(&path, &answer.body).map_err(|error| {
            rmcp::ErrorData::internal_error(
                format!("the route answered but the file could not be written: {error}"),
                None
            )
        })?;
        return Ok(CallToolResult::success(vec![ContentBlock::text(format!(
            "{head} — the audio answer was written to {}; play the file or send \
             it on, the bytes never ride the context.",
            path.display()
        ))]));
    }
    let body_text = match serde_json::from_slice::<serde_json::Value>(&answer.body) {
        Ok(value) => serde_json::to_string_pretty(&value)
            .unwrap_or_else(|_| String::from_utf8_lossy(&answer.body).into_owned()),
        Err(_) => String::from_utf8_lossy(&answer.body).into_owned()
    };
    Ok(CallToolResult::success(vec![ContentBlock::text(format!(
        "{head}\n{body_text}"
    ))]))
}

#[cfg(test)]
mod tests {
    use std::fs::write;

    use super::package_row;
    use crate::config::Config;

    /// A configuration whose checkpoint names a package of one kind.
    fn config_with_kind(kind: &str) -> (tempfile::TempDir, Config) {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        write(
            dir.path().join("model.json"),
            format!(
                r#"{{"model": {{"id": "pkg-{kind}"}}, "services": {{"main": {{"kind": "{kind}"}}}}}}"#
            ),
        )
        .expect("the manifest");
        let config = Config {
            halogen_checkpoint: Some(dir.path().display().to_string()),
            ..Config::default()
        };
        (dir, config)
    }

    #[test]
    fn the_package_row_names_the_kind_the_tool_and_the_served_name() {
        for (kind, tool) in [
            ("text", "the chat model itself"),
            ("speech", "speak"),
            ("recognition", "transcribe"),
            ("image", "generate_image"),
            ("mesh", "the route tool")
        ] {
            let (_dir, config) = config_with_kind(kind);
            let row = package_row(&config).expect("the row");
            assert!(
                row.starts_with(&format!("pkg-{kind} | {kind} | {tool} | served |")),
                "{row}"
            );
            assert!(row.contains("Loom package at"), "{row}");
        }
    }

    #[test]
    fn the_embedding_package_row_says_it_is_not_served() {
        let (_dir, config) = config_with_kind("embedding");
        let row = package_row(&config).expect("the row");
        assert!(
            row.starts_with("pkg-embedding | embedding | none | not served |"),
            "{row}"
        );
        assert!(row.contains("does not serve"), "{row}");
    }

    #[test]
    fn a_package_whose_manifest_names_no_kind_still_rows() {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        write(dir.path().join("model.json"), r#"{"model": {"id": "pkg"}}"#).expect("the manifest");
        let config = Config {
            halogen_checkpoint: Some(dir.path().display().to_string()),
            ..Config::default()
        };
        let row = package_row(&config).expect("the row");
        assert!(
            row.starts_with("pkg | unknown | the route tool | served |"),
            "{row}"
        );
    }

    #[test]
    fn no_package_names_no_row() {
        assert!(package_row(&Config::default()).is_none());
    }
}
