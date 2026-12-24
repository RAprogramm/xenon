// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The judgement of a text: the decision with a probability for every
//! named option, and the moderation label of the same text.

use rmcp::model::{CallToolResult, ContentBlock};

use crate::mcp::{DecideRequest, ModerateRequest, client::LocalServer, tool_error};

/// Decide over named options and answer with the payload of the route.
pub(super) async fn decide(
    local: &LocalServer,
    request: DecideRequest
) -> Result<CallToolResult, rmcp::ErrorData> {
    let body = serde_json::json!({
        "model": "decider-0.8b",
        "state": request.state,
        "questions": request.questions
    });
    let payload = local
        .post_json("/v1/systemone", &body)
        .await
        .map_err(|error| tool_error("the decision model refused", &error, &body))?;
    Ok(CallToolResult::success(vec![ContentBlock::json(payload)?]))
}

/// Label content Safe, Unsafe or Controversial and answer with the payload
/// of the route.
pub(super) async fn moderate(
    local: &LocalServer,
    request: ModerateRequest
) -> Result<CallToolResult, rmcp::ErrorData> {
    let body = serde_json::json!({
        "model": "qwen3guard-gen-0.6b",
        "input": request.input
    });
    let payload = local
        .post_json("/v1/moderations", &body)
        .await
        .map_err(|error| tool_error("the moderation model refused", &error, &body))?;
    Ok(CallToolResult::success(vec![ContentBlock::json(payload)?]))
}
