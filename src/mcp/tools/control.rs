// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The machine itself over the same door: the status report, the server it
//! brings up and takes down, and the settings it reads and writes.

use rmcp::model::{CallToolResult, ContentBlock};

use crate::{
    cli::handlers::server::start as bring_up_server,
    config::Config,
    mcp::{ConfigRequest, client::LocalServer, config_tool, tool_error},
    server::{status::build_status_report, stop_server}
};

/// Read the machine and server status as one JSON report.
pub(super) async fn status(config: &Config) -> Result<CallToolResult, rmcp::ErrorData> {
    let report = build_status_report(config)
        .await
        .map_err(|error| rmcp::ErrorData::internal_error(error.to_string(), None))?;
    let body = serde_json::to_string_pretty(&report)
        .map_err(|error| rmcp::ErrorData::internal_error(error.to_string(), None))?;
    Ok(CallToolResult::success(vec![ContentBlock::text(body)]))
}

/// Start the server with the last used model and answer with its address.
pub(super) async fn start(
    local: &LocalServer,
    config: &Config
) -> Result<CallToolResult, rmcp::ErrorData> {
    bring_up_server(config)
        .await
        .map_err(|error| tool_error("the server did not start", &error, &serde_json::json!({})))?;
    Ok(CallToolResult::success(vec![ContentBlock::text(format!(
        "The server is up and answers on {}.",
        local.base_url()
    ))]))
}

/// Stop the running server; the settings and the installed models stay.
pub(super) async fn stop() -> Result<CallToolResult, rmcp::ErrorData> {
    stop_server()
        .await
        .map_err(|error| tool_error("the server did not stop", &error, &serde_json::json!({})))?;
    Ok(CallToolResult::success(vec![ContentBlock::text(
        "The server is stopped.".to_string()
    )]))
}

/// Read and change the machine settings: list, get, or set.
///
/// A refused action or key is answered as text, so the tool never fails the
/// call for the agent.
pub(super) async fn settings(
    config: &Config,
    request: ConfigRequest
) -> Result<CallToolResult, rmcp::ErrorData> {
    let action = request.action.trim().to_ascii_lowercase();
    let body = match action.as_str() {
        "list" => config_tool::list(config),
        "get" => config_tool::get(config, request.key.as_deref()),
        "set" => config_tool::set(config, request.key.as_deref(), request.value.as_deref()).await,
        other => format!("`{other}` is no action — name one: list, get, set.")
    };
    Ok(CallToolResult::success(vec![ContentBlock::text(body)]))
}
