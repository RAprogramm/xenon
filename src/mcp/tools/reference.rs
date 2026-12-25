// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! What the machine wrote down: the documentation pages of the server, read
//! offline, the log it keeps while it runs, and the CLI journal of its own
//! runs.

use rmcp::model::{CallToolResult, ContentBlock};

use crate::{
    knowledge,
    mcp::{DocsRequest, EventsRequest, LogsRequest, events_tool, logs_tool},
    server::log_dir
};

/// Read the newest lines of the CLI journal: what `xenon` did, in order.
///
/// A journal that cannot be read or that holds nothing yet is an answer like
/// any other, so the tool never fails the call for the agent.
pub(super) fn events(request: &EventsRequest) -> CallToolResult {
    let tail = request
        .tail
        .unwrap_or(events_tool::DEFAULT_TAIL)
        .clamp(1, events_tool::MAX_TAIL);
    let lines = match events_tool::read_tail(tail) {
        Ok(lines) => lines,
        Err(error) => {
            return CallToolResult::success(vec![ContentBlock::text(format!(
                "The journal is not readable: {error}"
            ))]);
        }
    };
    let body = events_tool::select(&lines, request.level.as_deref(), request.command.as_deref());
    let body = if body.trim().is_empty() {
        "No journal lines match at this time.".to_string()
    } else {
        body
    };
    CallToolResult::success(vec![ContentBlock::text(body)])
}

/// Describe this machine: the versions in play, where things live, and what
/// the journal keeps.
pub(super) fn about() -> CallToolResult {
    let dir = log_dir();
    let body = format!(
        concat!(
            "Xenon {version}\n",
            "A management CLI for the Halogen Flash server on this machine.\n",
            "\n",
            "The server: the podman container named halogen-flash, on port {port}, ",
            "serving the OpenAI-shaped API under a stable model alias.\n",
            "The logs: the server log through `xenon log` (podman), the CLI journal in {dir} ",
            "through the events tool.\n",
            "The knowledge: the server's own documentation pages, read offline through the docs tool."
        ),
        version = env!("CARGO_PKG_VERSION"),
        port = crate::config::Config::DEFAULT_PORT,
        dir = dir.display()
    );
    CallToolResult::success(vec![ContentBlock::text(body)])
}

/// List the pages of the knowledge base, read one, or search them.
///
/// A page is answered whole with its heading, so the agent reads the text
/// the author wrote instead of a summary of it.
pub(super) fn docs(request: DocsRequest) -> Result<CallToolResult, rmcp::ErrorData> {
    if let Some(query) = request.query {
        let body = knowledge::search_answer(&query);
        return Ok(CallToolResult::success(vec![ContentBlock::text(body)]));
    }
    if let Some(page) = request.page {
        let text = knowledge::read_page(&page)
            .map_err(|error| rmcp::ErrorData::internal_error(error.to_string(), None))?;
        return Ok(CallToolResult::success(vec![ContentBlock::text(text)]));
    }
    let manifest = knowledge::manifest();
    let mut body = format!("The knowledge base holds {} pages.\n", manifest.pages.len());
    for page in &manifest.pages {
        body.push_str("  ");
        body.push_str(&page.file);
        body.push_str(" — ");
        body.push_str(&page.title);
        body.push('\n');
    }
    body.push_str("Read one with the page argument, or search with the query argument.");
    Ok(CallToolResult::success(vec![ContentBlock::text(body)]))
}

/// Read the newest lines of the server log, kept by the level filter.
///
/// A log that cannot be read is an answer like any other, so the tool never
/// fails the call for the agent.
pub(super) async fn logs(request: LogsRequest) -> Result<CallToolResult, rmcp::ErrorData> {
    let tail = request
        .tail
        .unwrap_or(logs_tool::DEFAULT_LOG_TAIL)
        .clamp(1, logs_tool::MAX_LOG_TAIL);
    let raw = match logs_tool::read(tail).await {
        Ok(raw) => raw,
        Err(message) => return Ok(CallToolResult::success(vec![ContentBlock::text(message)]))
    };
    let body = match logs_tool::select(&raw, request.level.as_deref()) {
        Ok(body) if !body.trim().is_empty() => body,
        Ok(_) => "No log lines match at this time.".to_string(),
        Err(message) => return Err(rmcp::ErrorData::internal_error(message, None))
    };
    Ok(CallToolResult::success(vec![ContentBlock::text(body)]))
}
