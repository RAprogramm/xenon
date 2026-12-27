// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The tools the agent calls: the models of the machine and the machine
//! itself, over the MCP door.
//!
//! The router scans the `#[tool]` items of the one impl block it is
//! attached to, so every tool keeps its signature here and hands the work
//! to the module that owns the concern.

use std::sync::Arc;

use rmcp::{handler::server::wrapper::Parameters, model::CallToolResult, tool, tool_router};

use super::{McpServer, client};
use crate::{
    config::Config,
    mcp::{
        ConfigRequest, DecideRequest, DocsRequest, EmbedRequest, EventsRequest, ImageRequest,
        LogsRequest, ModerateRequest, Nothing, RerankRequest, RouteRequest, SpeakRequest,
        TranscribeRequest
    },
    weights::{PackageKind, loom_package_dir, loom_package_kind, loom_package_name}
};

mod catalog;
mod compute;
mod control;
mod judgement;
mod reference;
mod speech;

/// The model id a tool sends for the route it calls.
///
/// When the checkpoint names a Loom program package of the kind the route
/// serves, the package is what answers, and the request must name the id
/// the package serves under — a sidecar id would pull the request to the
/// NPU model instead. Any other package, or no package at all, leaves the
/// sidecar id standing.
pub(super) fn served_model_id(config: &Config, kind: PackageKind, sidecar: &str) -> String {
    match loom_package_dir(config) {
        Some(dir) if loom_package_kind(&dir) == Some(kind) => loom_package_name(config, &dir),
        _ => sidecar.to_string()
    }
}

#[tool_router(router = tool_router)]
impl McpServer {
    /// Build the server the configuration points at.
    #[must_use]
    pub fn new(config: &Config) -> Self {
        Self {
            local:       Arc::new(client::LocalServer::from_config(config)),
            config:      Arc::new(config.clone()),
            tool_router: Self::tool_router()
        }
    }

    /// The models of this machine, by task.
    ///
    /// Call this first when a task may fit a specialized model: the answer
    /// names every model, what it does, which tool serves it, and whether
    /// it is installed.
    #[tool(
        description = "The models of this machine, by task: every model, what it does, which tool serves the task, and whether it is installed. Call this first when a task may fit a specialized model instead of the big chat model."
    )]
    pub async fn models(&self, Parameters(_): Parameters<Nothing>) -> String {
        catalog::models(&self.local, &self.config)
    }

    /// Call any route of the API with any JSON body — the code mode of
    /// the server.
    #[tool(
        description = "Call any route of the OpenAI-shaped API directly: name the path (/v1/chat/completions, /v1/models, /v1/embeddings, /v1/moderations, ...) and the JSON body — with a body the call POSTs, without one it GETs. The answer carries the status and the body as they arrived. Use to reach the models the dedicated tools do not wrap (the streaming guard, the spotter, a newly installed model), to batch several requests, and to pipeline them in your own code. The models tool lists the models and their routes; /v1/models lists the served ids."
    )]
    pub async fn route(
        &self,
        Parameters(request): Parameters<RouteRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        catalog::route(&self.local, request).await
    }

    /// Render an image from a text prompt.
    #[tool(
        description = "Render an image from a text prompt with FLUX.2-klein-4B: icons, diagrams, illustrations, 256 to 1024 pixels. Use when the user asks for a picture, an image or a drawing. Write a visual prompt — the subject, the style, the composition — this is not a chat model."
    )]
    pub async fn generate_image(
        &self,
        Parameters(request): Parameters<ImageRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        compute::generate_image(&self.local, &self.config, request).await
    }

    /// Speak a text out loud.
    #[tool(
        description = "Speak a text out loud with Qwen3-TTS CustomVoice (nine preset voices, about two and a half minutes a call). Use when the user asks to say, read aloud or voice something, or to hear a reply. The answer carries the path of the WAV file written on this machine; play or forward that file, it never rides the context."
    )]
    pub async fn speak(
        &self,
        Parameters(request): Parameters<SpeakRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        speech::speak(&self.local, &self.config, request).await
    }

    /// Transcribe a WAV recording.
    #[tool(
        description = "Turn a WAV recording into text with Qwen3-ASR (up to 20 minutes, the language detected on its own). Use for meetings, voice notes and dictation when the user points at an audio file on this machine."
    )]
    pub async fn transcribe(
        &self,
        Parameters(request): Parameters<TranscribeRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        speech::transcribe(&self.local, &self.config, request).await
    }

    /// Embed texts into vectors.
    #[tool(
        description = "Embed texts into 1024-dimension vectors with Qwen3-Embedding, for search, clustering and similarity. A text that searches carries the model's Instruct line; the texts that are searched do not."
    )]
    pub async fn embed(
        &self,
        Parameters(request): Parameters<EmbedRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        compute::embed(&self.local, request).await
    }

    /// Score documents against a query.
    #[tool(
        description = "Score documents against a query with Qwen3-Reranker, in the Cohere and Jina shape: results sorted by relevance_score. Use to order search results or pick the passages that answer a question."
    )]
    pub async fn rerank(
        &self,
        Parameters(request): Parameters<RerankRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        compute::rerank(&self.local, request).await
    }

    /// Decide with probabilities over named options.
    #[tool(
        description = "One-pass decisions with a probability for every option, in tens of milliseconds, with Decider. Use for routing, classification, yes-or-no and scoring questions about a text — where the big model would think for seconds. state is the text to judge; questions carry a type (`choice`, `noul`, `score`), `instructions`, and `criteria` — a map of option to description for a choice (2 to 10), an ordered list of levels for a score."
    )]
    pub async fn decide(
        &self,
        Parameters(request): Parameters<DecideRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        judgement::decide(&self.local, request).await
    }

    /// Label content Safe, Unsafe or Controversial.
    #[tool(
        description = "Label content Safe, Unsafe or Controversial with probabilities, in the OpenAI moderations shape, with Qwen3Guard. Use to check a message, a prompt or a draft before it reaches the user."
    )]
    pub async fn moderate(
        &self,
        Parameters(request): Parameters<ModerateRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        judgement::moderate(&self.local, request).await
    }

    /// Read the server's official documentation, offline.
    #[tool(
        description = "Read the local knowledge base of the server, written by its author: every documentation page (FLAGS, api, NPU, images, sessions, quantize, gguf, troubleshooting and the rest), fetched by `xenon learn`. Call with no arguments to list the pages, with a page to read it whole, or with a query to find the matching passages across every page, each kept whole with its heading. Use before guessing how the server or its models behave."
    )]
    pub async fn docs(
        &self,
        Parameters(request): Parameters<DocsRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        reference::docs(request)
    }

    /// Read the server log on demand, the newest lines with a level filter.
    #[tool(
        description = "Read the Halogen Flash server log on demand: the newest lines of the running server, with a level filter (`info`, `warn`, `error`) that keeps the signal and drops the noise. Use to see what the server said — the startup, the requests, the errors — without a terminal."
    )]
    pub async fn logs(
        &self,
        Parameters(request): Parameters<LogsRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        reference::logs(request).await
    }

    /// Read the CLI journal: what `xenon` itself did, in order, as events.
    #[tool(
        description = "Read the journal this CLI keeps of its own runs: one JSON line per event, with the level, the command, the fields, and the duration of each run. The level filter keeps `info`, `warn`, or `error`; the command filter keeps the lines of one `xenon <command>` run. Use to answer what a failed start, upgrade, or model switch did and why — the story of the machine's management, not the server's."
    )]
    pub async fn events(&self, Parameters(request): Parameters<EventsRequest>) -> CallToolResult {
        reference::events(&request)
    }

    /// Describe this machine: the versions in play and where the logs live.
    #[tool(
        description = "Describe this machine: the Xenon version, the server it manages (container name, port, API shape), and where the logs live — the server log through `xenon log` and the CLI journal through the events tool. Call this to orient on the machine before diagnosing."
    )]
    pub async fn about(&self) -> CallToolResult {
        reference::about()
    }

    /// Read the machine and server status as one report.
    #[tool(
        description = "Read the status of this machine and the Halogen Flash server as one JSON report: whether the server runs, which model is loaded, the versions, the last checks, and the warnings with their codes. Call this to learn the current state before acting on the machine."
    )]
    pub async fn status(
        &self,
        Parameters(_): Parameters<Nothing>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        control::status(&self.config).await
    }

    /// Start the server with the last used model.
    #[tool(
        description = "Start the Halogen Flash server on this machine, loading the last used model when one was used before. A cold start can take a few minutes; the call answers when the server is up. Call status first to check whether it already runs."
    )]
    pub async fn start(
        &self,
        Parameters(_): Parameters<Nothing>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        control::start(&self.local, &self.config).await
    }

    /// Stop the running server.
    #[tool(
        description = "Stop the Halogen Flash server on this machine: the running model stops and the server stops. The settings and the installed models stay. Call status first to check whether it runs."
    )]
    pub async fn stop(
        &self,
        Parameters(_): Parameters<Nothing>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        control::stop().await
    }

    /// Read and change the machine settings.
    #[tool(
        description = "Read and change the settings of this machine: list shows every setting with its value (secrets masked), get reads one, set writes one into the settings file — the rest of the file survives, an empty value removes the setting. A set applies on the next start; restart the model to apply it now. The keys name themselves in list."
    )]
    pub async fn config(
        &self,
        Parameters(request): Parameters<ConfigRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        control::settings(&self.config, request).await
    }
}

#[cfg(test)]
mod tests {
    use std::fs::write;

    use super::served_model_id;
    use crate::{config::Config, weights::PackageKind};

    #[test]
    fn the_control_tools_are_named_by_the_door() {
        let tools = crate::mcp::tools::McpServer::tool_router().list_all();
        let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_ref()).collect();
        for expected in ["status", "start", "stop", "config", "route"] {
            assert!(
                names.contains(&expected),
                "the door names {expected}: {names:?}"
            );
        }
    }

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
    fn the_package_of_the_tool_kind_names_the_request() {
        let (_dir, config) = config_with_kind("speech");
        assert_eq!(
            served_model_id(&config, PackageKind::Speech, "sidecar"),
            "pkg-speech"
        );
        let (_dir, config) = config_with_kind("recognition");
        assert_eq!(
            served_model_id(&config, PackageKind::Recognition, "sidecar"),
            "pkg-recognition"
        );
        let (_dir, config) = config_with_kind("image");
        assert_eq!(
            served_model_id(&config, PackageKind::Image, "sidecar"),
            "pkg-image"
        );
    }

    #[test]
    fn a_package_of_another_kind_leaves_the_sidecar_id_standing() {
        let (_dir, config) = config_with_kind("text");
        assert_eq!(
            served_model_id(&config, PackageKind::Speech, "sidecar"),
            "sidecar"
        );
    }

    #[test]
    fn no_package_leaves_the_sidecar_id_standing() {
        let config = Config::default();
        assert_eq!(
            served_model_id(&config, PackageKind::Image, "sidecar"),
            "sidecar"
        );
    }
}
