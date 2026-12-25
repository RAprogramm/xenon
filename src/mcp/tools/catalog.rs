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
    registry::{dir_size_human, local::load}
};

/// The models of this machine, by task, with the tool that serves each.
pub(super) fn models(local: &LocalServer, config: &Config) -> String {
    let mut lines = vec!["MODEL | TASK | TOOL | STATUS | SIZE | WHAT IT DOES".to_string()];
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
