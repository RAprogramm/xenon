// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! What the machine wrote down: the documentation pages of the server, read
//! offline, and the log it keeps while it runs.

use rmcp::model::{CallToolResult, ContentBlock};

use crate::{
    knowledge,
    mcp::{DocsRequest, LogsRequest, logs_tool}
};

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
