// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The compute the machine does on a request: the image rendered from a
//! prompt, and the vectors that search and score texts.

use rmcp::model::{CallToolResult, ContentBlock};

use super::served_model_id;
use crate::{
    config::Config,
    mcp::{EmbedRequest, ImageRequest, RerankRequest, client::LocalServer, tool_error},
    weights::PackageKind
};

/// Render an image from a text prompt and answer with the image block.
///
/// The request names the id the image route answers as: the Loom image
/// package when the checkpoint names one, the NPU sidecar otherwise.
///
/// The base64 never rides the context: the picture goes out as an image
/// block and nothing else.
pub(super) async fn generate_image(
    local: &LocalServer,
    config: &Config,
    request: ImageRequest
) -> Result<CallToolResult, rmcp::ErrorData> {
    let mut body = serde_json::json!({
        "model": served_model_id(config, PackageKind::Image, "flux2-klein-4b"),
        "prompt": request.prompt
    });
    if let Some(size) = request.size {
        body["size"] = serde_json::Value::String(size);
    }
    let payload = local
        .post_json("/v1/images/generations", &body)
        .await
        .map_err(|error| tool_error("the image model refused", &error, &body))?;
    let mut content = Vec::new();
    let encoded = payload
        .get("data")
        .and_then(serde_json::Value::as_array)
        .and_then(|data| data.first())
        .and_then(|first| first.get("b64_json"))
        .and_then(serde_json::Value::as_str);
    match encoded {
        Some(png) => content.push(ContentBlock::image(png, "image/png")),
        None => content.push(ContentBlock::text(
            "The server answered without an image.".to_string()
        ))
    }
    Ok(CallToolResult::success(content))
}

/// Embed texts into vectors and answer with the payload of the route.
pub(super) async fn embed(
    local: &LocalServer,
    request: EmbedRequest
) -> Result<CallToolResult, rmcp::ErrorData> {
    let body = serde_json::json!({
        "model": "qwen3-embedding-0.6b",
        "input": request.input
    });
    let payload = local
        .post_json("/v1/embeddings", &body)
        .await
        .map_err(|error| tool_error("the embedding model refused", &error, &body))?;
    Ok(CallToolResult::success(vec![ContentBlock::json(payload)?]))
}

/// Score documents against a query and answer with the payload of the route.
pub(super) async fn rerank(
    local: &LocalServer,
    request: RerankRequest
) -> Result<CallToolResult, rmcp::ErrorData> {
    let mut body = serde_json::json!({
        "model": "qwen3-reranker-0.6b",
        "query": request.query,
        "documents": request.documents
    });
    if let Some(top_n) = request.top_n {
        body["top_n"] = serde_json::Value::from(top_n);
    }
    let payload = local
        .post_json("/v1/rerank", &body)
        .await
        .map_err(|error| tool_error("the reranker refused", &error, &body))?;
    Ok(CallToolResult::success(vec![ContentBlock::json(payload)?]))
}
