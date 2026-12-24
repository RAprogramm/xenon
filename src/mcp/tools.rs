// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The tools the agent calls: the models of the machine and the machine
//! itself, over the MCP door.

use std::{env::temp_dir, fs::write, sync::Arc};

use requests::{
    ConfigRequest, DecideRequest, DocsRequest, EmbedRequest, ImageRequest, LogsRequest,
    ModerateRequest, Nothing, RerankRequest, RouteRequest, SpeakRequest, TranscribeRequest
};
use rmcp::{
    handler::server::wrapper::Parameters,
    model::{CallToolResult, ContentBlock},
    tool, tool_router
};
use xenon_models::catalog::{MODELS, Task};

use super::{McpServer, client, config_tool, logs_tool, requests, tool_error};
use crate::{
    cli::handlers::server::start,
    config::Config,
    knowledge,
    server::{status::build_status_report, stop_server}
};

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
        for entry in crate::registry::local::load().unwrap_or_default() {
            let dir = entry.dir(&self.config);
            let size = if entry.is_downloaded(&self.config) {
                crate::registry::dir_size_human(&dir)
            } else {
                format!(
                    "~{} GiB",
                    crate::registry::gibibytes(entry.model.total_bytes())
                )
            };
            let status = if entry.is_downloaded(&self.config) {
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
            self.local.base_url()
        ));
        lines.join("\n")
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
        let path = request.path.trim();
        if !path.starts_with("/v1/") {
            return Ok(CallToolResult::success(vec![ContentBlock::text(format!(
                "`{path}` names no route of the API — a path starts with `/v1/`, \
                 and the `models` tool names the routes the models serve."
            ))]));
        }
        let body = request.body.as_ref();
        let answer = self.local.route(path, body).await.map_err(|error| {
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
            let path =
                temp_dir().join(format!("xenon-route-{}-{nanos}.{ext}", std::process::id()));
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

    /// Render an image from a text prompt.
    #[tool(
        description = "Render an image from a text prompt with FLUX.2-klein-4B: icons, diagrams, illustrations, 256 to 1024 pixels. Use when the user asks for a picture, an image or a drawing. Write a visual prompt — the subject, the style, the composition — this is not a chat model."
    )]
    pub async fn generate_image(
        &self,
        Parameters(request): Parameters<ImageRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let mut body = serde_json::json!({
            "model": "flux2-klein-4b",
            "prompt": request.prompt
        });
        if let Some(size) = request.size {
            body["size"] = serde_json::Value::String(size);
        }
        let payload = self
            .local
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

    /// Speak a text out loud.
    #[tool(
        description = "Speak a text out loud with Qwen3-TTS CustomVoice (nine preset voices, about two and a half minutes a call). Use when the user asks to say, read aloud or voice something, or to hear a reply. The answer carries the path of the WAV file written on this machine; play or forward that file, it never rides the context."
    )]
    pub async fn speak(
        &self,
        Parameters(request): Parameters<SpeakRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let body = serde_json::json!({
            "model": "qwen3-tts-0.6b-customvoice",
            "input": request.text,
            "voice": request.voice.unwrap_or_else(|| "serena".to_string()),
            "response_format": "wav"
        });
        let audio = self
            .local
            .post_json_bytes("/v1/audio/speech", &body)
            .await
            .map_err(|error| tool_error("the speech model refused", &error, &body))?;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = temp_dir().join(format!("xenon-speak-{}-{nanos}.wav", std::process::id()));
        write(&path, &audio).map_err(|error| {
            rmcp::ErrorData::internal_error(
                format!("the speech was rendered but the file could not be written: {error}"),
                None
            )
        })?;
        Ok(CallToolResult::success(vec![ContentBlock::text(format!(
            "The speech of {} characters was written to {} — play the file or send it on.",
            request.text.chars().count(),
            path.display()
        ))]))
    }

    /// Transcribe a WAV recording.
    #[tool(
        description = "Turn a WAV recording into text with Qwen3-ASR (up to 20 minutes, the language detected on its own). Use for meetings, voice notes and dictation when the user points at an audio file on this machine."
    )]
    pub async fn transcribe(
        &self,
        Parameters(request): Parameters<TranscribeRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let request_body = serde_json::json!({"path": request.path});
        let payload = self
            .local
            .post_wav(
                "/v1/audio/transcriptions",
                "qwen3-asr-0.6b",
                std::path::Path::new(&request.path),
                request.language.as_deref()
            )
            .await
            .map_err(|error| {
                tool_error("the transcription model refused", &error, &request_body)
            })?;
        Ok(CallToolResult::success(vec![ContentBlock::json(payload)?]))
    }

    /// Embed texts into vectors.
    #[tool(
        description = "Embed texts into 1024-dimension vectors with Qwen3-Embedding, for search, clustering and similarity. A text that searches carries the model's Instruct line; the texts that are searched do not."
    )]
    pub async fn embed(
        &self,
        Parameters(request): Parameters<EmbedRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let body = serde_json::json!({
            "model": "qwen3-embedding-0.6b",
            "input": request.input
        });
        let payload = self
            .local
            .post_json("/v1/embeddings", &body)
            .await
            .map_err(|error| tool_error("the embedding model refused", &error, &body))?;
        Ok(CallToolResult::success(vec![ContentBlock::json(payload)?]))
    }

    /// Score documents against a query.
    #[tool(
        description = "Score documents against a query with Qwen3-Reranker, in the Cohere and Jina shape: results sorted by relevance_score. Use to order search results or pick the passages that answer a question."
    )]
    pub async fn rerank(
        &self,
        Parameters(request): Parameters<RerankRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let mut body = serde_json::json!({
            "model": "qwen3-reranker-0.6b",
            "query": request.query,
            "documents": request.documents
        });
        if let Some(top_n) = request.top_n {
            body["top_n"] = serde_json::Value::from(top_n);
        }
        let payload = self
            .local
            .post_json("/v1/rerank", &body)
            .await
            .map_err(|error| tool_error("the reranker refused", &error, &body))?;
        Ok(CallToolResult::success(vec![ContentBlock::json(payload)?]))
    }

    /// Decide with probabilities over named options.
    #[tool(
        description = "One-pass decisions with a probability for every option, in tens of milliseconds, with Decider. Use for routing, classification, yes-or-no and scoring questions about a text — where the big model would think for seconds. state is the text to judge; questions carry a type (`choice`, `noul`, `score`), `instructions`, and `criteria` — a map of option to description for a choice (2 to 10), an ordered list of levels for a score."
    )]
    pub async fn decide(
        &self,
        Parameters(request): Parameters<DecideRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let body = serde_json::json!({
            "model": "decider-0.8b",
            "state": request.state,
            "questions": request.questions
        });
        let payload = self
            .local
            .post_json("/v1/systemone", &body)
            .await
            .map_err(|error| tool_error("the decision model refused", &error, &body))?;
        Ok(CallToolResult::success(vec![ContentBlock::json(payload)?]))
    }

    /// Label content Safe, Unsafe or Controversial.
    #[tool(
        description = "Label content Safe, Unsafe or Controversial with probabilities, in the OpenAI moderations shape, with Qwen3Guard. Use to check a message, a prompt or a draft before it reaches the user."
    )]
    pub async fn moderate(
        &self,
        Parameters(request): Parameters<ModerateRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let body = serde_json::json!({
            "model": "qwen3guard-gen-0.6b",
            "input": request.input
        });
        let payload = self
            .local
            .post_json("/v1/moderations", &body)
            .await
            .map_err(|error| tool_error("the moderation model refused", &error, &body))?;
        Ok(CallToolResult::success(vec![ContentBlock::json(payload)?]))
    }

    /// Read the server's official documentation, offline.
    #[tool(
        description = "Read the local knowledge base of the server, written by its author: every documentation page (FLAGS, api, NPU, images, sessions, quantize, gguf, troubleshooting and the rest), fetched by `xenon learn`. Call with no arguments to list the pages, with a page to read it whole, or with a query to find the matching passages across every page, each kept whole with its heading. Use before guessing how the server or its models behave."
    )]
    pub async fn docs(
        &self,
        Parameters(request): Parameters<DocsRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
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

    /// Read the server log on demand, the newest lines with a level filter.
    #[tool(
        description = "Read the Halogen Flash server log on demand: the newest lines of the running server, with a level filter (`info`, `warn`, `error`) that keeps the signal and drops the noise. Use to see what the server said — the startup, the requests, the errors — without a terminal."
    )]
    pub async fn logs(
        &self,
        Parameters(request): Parameters<LogsRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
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

    /// Read the machine and server status as one report.
    #[tool(
        description = "Read the status of this machine and the Halogen Flash server as one JSON report: whether the server runs, which model is loaded, the versions, the last checks, and the warnings with their codes. Call this to learn the current state before acting on the machine."
    )]
    pub async fn status(
        &self,
        Parameters(_): Parameters<Nothing>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let report = build_status_report(&self.config)
            .await
            .map_err(|error| rmcp::ErrorData::internal_error(error.to_string(), None))?;
        let body = serde_json::to_string_pretty(&report)
            .map_err(|error| rmcp::ErrorData::internal_error(error.to_string(), None))?;
        Ok(CallToolResult::success(vec![ContentBlock::text(body)]))
    }

    /// Start the server with the last used model.
    #[tool(
        description = "Start the Halogen Flash server on this machine, loading the last used model when one was used before. A cold start can take a few minutes; the call answers when the server is up. Call status first to check whether it already runs."
    )]
    pub async fn start(
        &self,
        Parameters(_): Parameters<Nothing>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        start(&self.config).await.map_err(|error| {
            tool_error("the server did not start", &error, &serde_json::json!({}))
        })?;
        Ok(CallToolResult::success(vec![ContentBlock::text(format!(
            "The server is up and answers on {}.",
            self.local.base_url()
        ))]))
    }

    /// Stop the running server.
    #[tool(
        description = "Stop the Halogen Flash server on this machine: the running model stops and the server stops. The settings and the installed models stay. Call status first to check whether it runs."
    )]
    pub async fn stop(
        &self,
        Parameters(_): Parameters<Nothing>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        stop_server().await.map_err(|error| {
            tool_error("the server did not stop", &error, &serde_json::json!({}))
        })?;
        Ok(CallToolResult::success(vec![ContentBlock::text(
            "The server is stopped.".to_string()
        )]))
    }

    /// Read and change the machine settings.
    #[tool(
        description = "Read and change the settings of this machine: list shows every setting with its value (secrets masked), get reads one, set writes one into the settings file — the rest of the file survives, an empty value removes the setting. A set applies on the next start; restart the model to apply it now. The keys name themselves in list."
    )]
    pub async fn config(
        &self,
        Parameters(request): Parameters<ConfigRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let action = request.action.trim().to_ascii_lowercase();
        let body = match action.as_str() {
            "list" => config_tool::list(&self.config),
            "get" => config_tool::get(&self.config, request.key.as_deref()),
            "set" => {
                config_tool::set(
                    &self.config,
                    request.key.as_deref(),
                    request.value.as_deref()
                )
                .await
            }
            other => format!("`{other}` is no action — name one: list, get, set.")
        };
        Ok(CallToolResult::success(vec![ContentBlock::text(body)]))
    }
}

#[cfg(test)]
mod tests {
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
}
