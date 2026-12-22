// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The model fleet over the Model Context Protocol.
//!
//! `xenon mcp` serves every specialized model of the machine as a tool an
//! agent can call by task: images, speech in and out, embeddings, rerank,
//! decisions, moderation. The tools carry the descriptions of
//! [`catalog`], so the agent picks the right model on its own, and the
//! calls land on the local Halogen Flash server, which runs the models.

use std::{env::temp_dir, fs::write};

use crate::cli::handlers::{config::apply_set, server::start};
pub mod client;

use std::sync::Arc;

use fleet_models::catalog::{FLEET, Task};
use rmcp::{
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, ContentBlock, ServerCapabilities},
    schemars::JsonSchema,
    service::ServiceExt,
    tool, tool_handler, tool_router
};
use serde::{Deserialize, Serialize};

use crate::{
    cli::{
        handlers::pretty_log::{self, Level},
        output::info
    },
    config::{Config, fields, source_path},
    error::AppError,
    knowledge,
    registry::MAIN_CONTAINER,
    server::{status::build_status_report, stop_server}
};

/// The server of the model fleet.
#[derive(Debug, Clone)]
pub struct FleetServer {
    local:       Arc<client::LocalServer>,
    config:      Arc<Config>,
    tool_router: ToolRouter<Self>
}

/// The arguments the fleet tool takes: none.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct Nothing {}

/// The arguments of the image tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct ImageRequest {
    /// What the picture shows. Write a visual prompt: the subject, the
    /// style, the composition — this goes to the image model as it is.
    pub prompt: String,
    /// The picture size as `WIDTHxHEIGHT`, from 256x256 to 1024x1024.
    /// Leave empty for the default.
    pub size:   Option<String>
}

/// The arguments of the speech tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SpeakRequest {
    /// The text to speak, up to about 4000 characters.
    pub text:  String,
    /// One of the nine preset voices: `aiden`, `dylan`, `eric`,
    /// `ono_anna`, `ryan`, `serena`, `sohee`, `uncle_fu`, `vivian`. The
    /// default is serena.
    pub voice: Option<String>
}

/// The arguments of the transcription tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct TranscribeRequest {
    /// The path of a WAV file on this machine, up to 20 minutes long.
    pub path:     String,
    /// The language of the recording, as a name or a two-letter code.
    /// Leave empty and the model detects it.
    pub language: Option<String>
}

/// The arguments of the embeddings tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct EmbedRequest {
    /// The texts to embed. A query that searches should carry the model's
    /// own `Instruct: <task>\nQuery: <text>` line; the texts that are
    /// searched should not.
    pub input: Vec<String>
}

/// The arguments of the rerank tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct RerankRequest {
    /// The query the documents are scored against.
    pub query:     String,
    /// The documents to score, as texts.
    pub documents: Vec<String>,
    /// How many of the best documents to return. The default returns all.
    pub top_n:     Option<u32>
}

/// The arguments of the decision tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct DecideRequest {
    /// The text the questions are about: a message, a passage, a review.
    pub state:     String,
    /// The questions in the System One shape: each carries a `type`
    /// (`choice`, `noul`, `score`), `instructions` naming the question, and
    /// `criteria` — for a `choice`, a map of option to description (2 to 10
    /// options); for a `score`, an ordered list of levels. The answer
    /// carries a probability for every option.
    pub questions: serde_json::Value
}

/// The arguments of the moderation tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct ModerateRequest {
    /// The text to label.
    pub input: String
}

/// The arguments of the log tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct LogsRequest {
    /// How many of the newest lines to return. The default is 50, the
    /// limit is 500.
    pub tail:  Option<u32>,
    /// The least level to return: `info`, `warn` or `error` — every line
    /// from the chosen level up. Leave empty for the raw lines.
    pub level: Option<String>
}

/// The arguments of the documentation tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct DocsRequest {
    /// The page to read, as its file name (`api.md`, `NPU.md`, `FLAGS.md`).
    /// Leave empty to list the pages the base holds.
    pub page:  Option<String>,
    /// Search the pages for this text and return the matching passages,
    /// each kept whole with its heading, instead of reading a whole page.
    pub query: Option<String>
}

/// The arguments of the raw route tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct RouteRequest {
    /// The path of the route to call, as the API names it:
    /// `/v1/chat/completions`, `/v1/models`, `/v1/embeddings`,
    /// `/v1/moderations`, `/v1/audio/speech` — any route of the API.
    pub path: String,
    /// The JSON body of the request. With a body the call POSTs it;
    /// without one the call GETs the path. The body carries the `model`
    /// field, which names the model the route serves it with.
    pub body: Option<serde_json::Value>
}

/// The arguments of the config tool.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct ConfigRequest {
    /// What to do with the settings: `list` to see every setting, `get` to
    /// read one, or `set` to change one.
    pub action: String,
    /// The setting the action works on, in any case, as it names itself in
    /// `list`. `get` and `set` require it.
    pub key:    Option<String>,
    /// The new value of the setting. `set` requires it; an empty value
    /// removes the setting from the file.
    pub value:  Option<String>
}

#[tool_router(router = tool_router)]
impl FleetServer {
    /// Build the server the configuration points at.
    #[must_use]
    pub fn new(config: &Config) -> Self {
        Self {
            local:       Arc::new(client::LocalServer::from_config(config)),
            config:      Arc::new(config.clone()),
            tool_router: Self::tool_router()
        }
    }

    /// The model fleet of this machine, by task.
    ///
    /// Call this first when a task may fit a specialized model: the answer
    /// names every model, what it does, which tool serves it, and whether
    /// it is installed.
    #[tool(
        description = "The model fleet of this machine, by task: every model, what it does, which tool serves the task, and whether it is installed. Call this first when a task may fit a specialized model instead of the big chat model."
    )]
    pub async fn fleet(&self, Parameters(_): Parameters<Nothing>) -> String {
        let mut lines = vec!["MODEL | TASK | TOOL | STATUS | SIZE | WHAT IT DOES".to_string()];
        for entry in FLEET {
            let tool = match entry.task {
                Task::Chat => "the chat model itself",
                Task::Decide => "decide",
                Task::Embed => "embed",
                Task::Rerank => "rerank",
                Task::Moderate => "moderate",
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
    /// the fleet.
    #[tool(
        description = "Call any route of the OpenAI-shaped API directly: name the path (/v1/chat/completions, /v1/models, /v1/embeddings, /v1/moderations, ...) and the JSON body — with a body the call POSTs, without one it GETs. The answer carries the status and the body as they arrived. Use to reach the models the dedicated tools do not wrap (the streaming guard, the spotter, a newly installed model), to batch several requests, and to pipeline them in your own code. fleet lists the models and their routes; /v1/models lists the served ids."
    )]
    pub async fn route(
        &self,
        Parameters(request): Parameters<RouteRequest>
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let path = request.path.trim();
        if !path.starts_with("/v1/") {
            return Ok(CallToolResult::success(vec![ContentBlock::text(format!(
                "`{path}` names no route of the API — a path starts with `/v1/`, \
                 and `fleet` names the routes the models serve."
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
            .unwrap_or(DEFAULT_LOG_TAIL)
            .clamp(1, MAX_LOG_TAIL);
        let raw = match read_container_log(tail).await {
            Ok(raw) => raw,
            Err(message) => return Ok(CallToolResult::success(vec![ContentBlock::text(message)]))
        };
        let body = match select_log_lines(&raw, request.level.as_deref()) {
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
        description = "Stop the Halogen Flash server on this machine: the running model stops and the server container is removed. The settings and the installed models stay. Call status first to check whether it runs."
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
            "list" => config_list(&self.config),
            "get" => config_get(&self.config, request.key.as_deref()),
            "set" => {
                config_set(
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

/// Every setting with its value, the secrets masked.
fn config_list(config: &Config) -> String {
    fields::all_keys()
        .iter()
        .map(|key| {
            let value = fields::try_get_all(config, key).unwrap_or_else(|| "—".to_string());
            format!(
                "{key} = {}",
                crate::cli::handlers::config::masked(key, &value)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The value of one setting, the secret masked.
fn config_get(config: &Config, key: Option<&str>) -> String {
    let Some(key) = key.map(str::trim).filter(|key| !key.is_empty()) else {
        return "get needs a key — name the setting; list shows every key.".to_string();
    };
    let key = key.to_ascii_uppercase();
    fields::try_get_all(config, &key).map_or_else(
        || format!("`{key}` names no setting — list shows every key."),
        |value| {
            format!(
                "{key} = {}",
                crate::cli::handlers::config::masked(&key, &value)
            )
        }
    )
}

/// Write one setting into the settings file, preserving the rest.
///
/// # Errors
///
/// Never: a refused key or a failed write answers as text, so the tool
/// never fails the call for the model.
async fn config_set(config: &Config, key: Option<&str>, value: Option<&str>) -> String {
    let (Some(key), Some(value)) = (key.map(str::trim).filter(|key| !key.is_empty()), value)
    else {
        return "set needs a key and a value — list shows every key.".to_string();
    };
    let key = key.to_ascii_uppercase();
    let previous = fields::try_get_all(config, &key);
    let mut config = config.clone();
    if let Err(error) = apply_set(&mut config, &key, value, &source_path()).await {
        return format!("the setting was refused: {error}");
    }
    let mut answer = format!(
        "{} = {} — the file is written; the setting applies on the next start, or restart the \
         model to apply it now.",
        key,
        crate::cli::handlers::config::masked(&key, value)
    );
    if let Some(warning) = fields::answer_change_warning(&key, previous.as_deref(), value) {
        answer.push(' ');
        answer.push_str(&warning);
    }
    answer
}

/// The lint below fires inside the code the `tool_handler` macro writes,
/// not in this file; the trait method it generates has no await, and that
/// is the macro's choice, not ours.
#[allow(clippy::unused_async_trait_impl)]
#[tool_handler(router = self.tool_router)]
impl rmcp::ServerHandler for FleetServer {
    fn get_info(&self) -> rmcp::model::InitializeResult {
        let mut info = rmcp::model::InitializeResult::new(
            ServerCapabilities::builder().enable_tools().build()
        );
        info.server_info = rmcp::model::Implementation::new("xenon", env!("CARGO_PKG_VERSION"));
        info.instructions = Some(
            "This server exposes the specialized models of the local Halogen Flash \
             machine as tools. Call fleet first when a task may fit a specialized \
             model; the big chat model stays the default for everything the tools \
             below do not cover. The machine itself is under the same door: status \
             reports the machine and the server, start and stop bring the server up \
             and down, and config reads and writes the settings. The API behind \
             every tool is OpenAI-shaped: the route tool calls any of its paths with \
             any JSON body, so several requests run as one piece of your code — \
             loops, batches and pipelines — instead of a tool call at a time."
                .to_string()
        );
        info
    }
}

/// The error a tool answers with when the server refuses the task.
///
/// The request rides along for the debugging eye, truncated: a long prompt
/// or a base64 payload must not blow the error back into the context.
fn tool_error(what: &str, error: &AppError, request: &serde_json::Value) -> rmcp::ErrorData {
    let echoed = serde_json::to_string(request).unwrap_or_default();
    let limit = 200;
    let echoed = if echoed.chars().count() > limit {
        let head: String = echoed.chars().take(limit).collect();
        format!("{head}…")
    } else {
        echoed
    };
    rmcp::ErrorData::internal_error(format!("{what}: {error}. The request was {echoed}"), None)
}

/// The number of log lines the log tool reads by default.
const DEFAULT_LOG_TAIL: u32 = 50;
/// The largest number of log lines the log tool reads.
const MAX_LOG_TAIL: u32 = 500;

/// The newest lines of the server container log, or why they cannot be read.
async fn read_container_log(tail: u32) -> Result<String, String> {
    let output = tokio::process::Command::new("podman")
        .args(["logs", "--tail", &tail.to_string(), MAIN_CONTAINER])
        .output()
        .await
        .map_err(|error| format!("the server log is not readable: {error}"))?;
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!(
            "the server log is not readable — {reason} Run `xenon start` to bring the server up."
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The lines the level filter keeps; every line when no level is named.
///
/// # Errors
///
/// Returns a message when the level is not one of `info`, `warn`, `error`.
fn select_log_lines(raw: &str, level: Option<&str>) -> Result<String, String> {
    let Some(level) = level else {
        return Ok(raw.trim_end().to_string());
    };
    let wanted = level.to_ascii_lowercase();
    let threshold = match wanted.as_str() {
        "info" => Level::Info,
        "warn" | "warning" => Level::Warning,
        "error" => Level::Error,
        other => {
            return Err(format!(
                "unknown level {other:?} — name one: info, warn, error"
            ));
        }
    };
    let kept: Vec<&str> = raw
        .lines()
        .filter(|line| {
            pretty_log::format_line(line.trim_end())
                .is_some_and(|entry| rank(entry.level) >= rank(threshold))
        })
        .collect();
    Ok(kept.join("\n"))
}

/// The place of a level in the filter order, quietest first.
const fn rank(level: Level) -> u8 {
    match level {
        Level::Muted => 0,
        Level::Info => 1,
        Level::Success => 2,
        Level::Warning => 3,
        Level::Error => 4
    }
}

/// Serve the fleet over the standard streams, the way an MCP client spawns
/// this command.
///
/// The answers go out on the descriptor the client reads. The process's own
/// report lines and the children it spawns write to the error stream, so the
/// protocol framing stays clean.
///
/// # Errors
///
/// Returns an error when the standard output cannot be taken for the protocol,
/// or when the stdio transport fails.
pub async fn run(config: &Config) -> crate::error::AppResult<()> {
    let reason = FleetServer::new(config)
        .serve((tokio::io::stdin(), crate::protocol::ProtocolStream::take()?))
        .await
        .map_err(|error| crate::error::AppError::Generic {
            message: format!("The fleet server failed to start: {error}")
        })?
        .waiting()
        .await
        .map_err(|error| crate::error::AppError::Generic {
            message: format!("The fleet server failed: {error}")
        })?;
    info(&format!("The fleet server stopped: {reason:?}"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{
        env::{remove_var, set_var},
        fs::{read_to_string, remove_file, write}
    };

    use base64::Engine;

    use super::*;
    use crate::testing::mock_server::MockServer;

    /// The base64 alphabet the tests check payloads against.
    const BASE64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

    /// Answer a request with what its route means to the tools.
    fn tools_responder(route: &str, _body: &[u8]) -> Vec<u8> {
        if route.contains("/v1/models") {
            b"{\"data\":[{\"id\":\"mock-model\"}]}".to_vec()
        } else if route.contains("/v1/chat/completions") {
            b"{\"choices\":[{\"message\":{\"content\":\"mock reply\"}}]}".to_vec()
        } else if route.contains("/v1/plain") {
            b"plain text answer".to_vec()
        } else if route.contains("/v1/images/generations") {
            b"{\"data\":[{\"b64_json\":\"aGVsbG8=\"}]}".to_vec()
        } else if route.contains("/v1/audio/transcriptions") {
            b"{\"text\":\"mock transcript\"}".to_vec()
        } else if route.contains("/v1/rerank") {
            b"{\"results\":[{\"index\":0,\"relevance_score\":0.9}]}".to_vec()
        } else if route.contains("/v1/systemone") {
            b"{\"answers\":{\"spam\":{\"choice\":\"yes\",\"probabilities\":{\"yes\":0.97}}}}"
                .to_vec()
        } else if route.contains("/v1/moderations") {
            b"{\"results\":[{\"flagged\":false,\"label\":\"Safe\"}]}".to_vec()
        } else if route.contains("/v1/audio/speech") {
            b"mock-wav-bytes".to_vec()
        } else {
            b"{\"data\":[{\"embedding\":[0.1,0.2]}]}".to_vec()
        }
    }

    /// A server that answers the routes the tools call, on a free port.
    fn mock_server() -> MockServer {
        MockServer::start(tools_responder)
    }

    fn server_at(port: u16) -> FleetServer {
        FleetServer::new(&Config {
            port: Some(port),
            ..Config::default()
        })
    }

    #[tokio::test]
    async fn the_image_tool_returns_one_image_and_no_base64_json() {
        let server = mock_server();
        let reply = server_at(server.port)
            .generate_image(Parameters(ImageRequest {
                prompt: "a cat in a helmet".to_string(),
                size:   None
            }))
            .await
            .expect("the image tool answers");
        let images = reply
            .content
            .iter()
            .filter(|block| block.as_image().is_some())
            .count();
        assert_eq!(images, 1, "exactly one image block");
        let text = format!("{reply:?}");
        assert!(
            !text.contains("b64_json"),
            "the base64 is not repeated: {text}"
        );
    }

    #[tokio::test]
    async fn the_speech_tool_writes_the_wav_to_disk_and_returns_its_path() {
        let server = mock_server();
        let reply = server_at(server.port)
            .speak(Parameters(SpeakRequest {
                text:  "hello".to_string(),
                voice: None
            }))
            .await
            .expect("the speech tool answers");
        let path = reply
            .content
            .iter()
            .filter_map(|block| block.as_text())
            .map(|text| text.text.clone())
            .find_map(|text| {
                text.split_whitespace()
                    .find(|word| {
                        word.starts_with('/') && word.to_ascii_lowercase().ends_with(".wav")
                    })
                    .map(str::to_string)
            })
            .expect("the answer names the wav file");
        assert!(
            std::path::Path::new(&path).exists(),
            "the wav file is on disk at {path}"
        );
        let text = format!("{reply:?}");
        assert!(!text.contains("Audio("), "no audio block rides the context");
        assert!(
            !text.contains(&BASE64.encode(b"mock-wav-bytes")),
            "no audio bytes ride the context: {text}"
        );
        let _ = remove_file(&path);
    }

    #[test]
    fn the_tool_error_echo_of_a_request_stays_short() {
        let error = AppError::Generic {
            message: "the server refused".to_string()
        };
        let huge = serde_json::json!({"prompt": "x".repeat(5000)});
        let data = tool_error("the image model refused", &error, &huge);
        let message = format!("{data:?}");
        assert!(
            message.len() < 400,
            "the echo stays short: {}",
            message.len()
        );
    }

    #[tokio::test]
    async fn the_fleet_tool_names_the_http_address() {
        let server = mock_server();
        let fleet = server_at(server.port).fleet(Parameters(Nothing {})).await;
        assert!(
            fleet.contains(&format!("http://127.0.0.1:{}", server.port)),
            "the address is named: {fleet}"
        );
        assert!(
            fleet.to_ascii_lowercase().contains("code"),
            "the code hint is there: {fleet}"
        );
    }

    #[tokio::test]
    async fn the_transcription_tool_reads_a_file() {
        let server = mock_server();
        let dir = tempfile::TempDir::new().expect("the work dir");
        let recording = dir.path().join("test.wav");
        write(&recording, b"RIFFmock").expect("the recording");
        let reply = server_at(server.port)
            .transcribe(Parameters(TranscribeRequest {
                path:     recording.to_string_lossy().to_string(),
                language: None
            }))
            .await
            .expect("the transcription tool answers");
        assert!(format!("{reply:?}").contains("mock transcript"));
    }

    #[tokio::test]
    async fn the_decision_tool_answers_with_probabilities() {
        let server = mock_server();
        let reply = server_at(server.port)
            .decide(Parameters(DecideRequest {
                state:     "WIN a FREE iPhone".to_string(),
                questions: serde_json::json!({"spam": {"type": "noul"}})
            }))
            .await
            .expect("the decision tool answers");
        assert!(format!("{reply:?}").contains("probabilities"));
    }

    #[tokio::test]
    async fn the_embed_rerank_and_moderation_tools_answer() {
        let server = mock_server();
        let fleet = server_at(server.port);
        let embedded = fleet
            .embed(Parameters(EmbedRequest {
                input: vec!["one".to_string(), "two".to_string()]
            }))
            .await
            .expect("embedded");
        assert!(format!("{embedded:?}").contains("embedding"));
        let ranked = fleet
            .rerank(Parameters(RerankRequest {
                query:     "how".to_string(),
                documents: vec!["a".to_string()],
                top_n:     Some(1)
            }))
            .await
            .expect("ranked");
        assert!(format!("{ranked:?}").contains("relevance_score"));
        let moderated = fleet
            .moderate(Parameters(ModerateRequest {
                input: "hello".to_string()
            }))
            .await
            .expect("moderated");
        assert!(format!("{moderated:?}").contains("Safe"));
    }

    #[tokio::test]
    async fn the_route_tool_calls_a_path_and_returns_the_status_and_body() {
        let server = mock_server();
        let fleet = server_at(server.port);
        let listed = fleet
            .route(Parameters(RouteRequest {
                path: "/v1/models".to_string(),
                body: None
            }))
            .await
            .expect("the route call answers");
        let text = format!("{listed:?}");
        assert!(text.contains("HTTP 200"), "the status is named: {text}");
        assert!(text.contains("mock-model"), "the body rides along: {text}");
        let replied = fleet
            .route(Parameters(RouteRequest {
                path: "/v1/chat/completions".to_string(),
                body: Some(serde_json::json!({
                    "model": "mock-model",
                    "messages": [{"role": "user", "content": "hi"}]
                }))
            }))
            .await
            .expect("the route call answers");
        assert!(
            format!("{replied:?}").contains("mock reply"),
            "the POST body carries: {replied:?}"
        );
    }

    #[tokio::test]
    async fn the_route_tool_refuses_a_path_outside_the_api() {
        let server = mock_server();
        let reply = server_at(server.port)
            .route(Parameters(RouteRequest {
                path: "/etc/passwd".to_string(),
                body: None
            }))
            .await
            .expect("the refusal answers as text, not an error");
        assert!(
            format!("{reply:?}").contains("/v1/"),
            "the refusal names the shape a path takes: {reply:?}"
        );
    }

    #[tokio::test]
    async fn the_route_tool_returns_a_plain_answer_as_text() {
        let server = mock_server();
        let reply = server_at(server.port)
            .route(Parameters(RouteRequest {
                path: "/v1/plain".to_string(),
                body: None
            }))
            .await
            .expect("the route call answers");
        assert!(
            format!("{reply:?}").contains("plain text answer"),
            "the raw text rides along: {reply:?}"
        );
    }

    #[tokio::test]
    async fn the_control_tools_are_named_by_the_door() {
        let tools = FleetServer::tool_router().list_all();
        let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_ref()).collect();
        for expected in ["status", "start", "stop", "config", "route"] {
            assert!(
                names.contains(&expected),
                "the door names {expected}: {names:?}"
            );
        }
    }

    /// # Notes
    ///
    /// - SAFETY: the test runs single-threaded and owns the process env here.
    /// - SAFETY: the test runs single-threaded and owns the process env here.
    #[tokio::test]
    async fn the_config_tool_lists_reads_and_writes_the_settings_file() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let file = dir.path().join("config.env");
        write(&file, "PORT=9999\n").expect("seed file");
        unsafe { set_var("XENON_CONFIG", &file) };
        let config = Config::load_ignoring_unknown_keys(&file).expect("the seed config loads");
        let server = FleetServer::new(&config);
        let listed = server
            .config(Parameters(ConfigRequest {
                action: "list".to_string(),
                key:    None,
                value:  None
            }))
            .await
            .expect("list answers");
        assert!(
            format!("{listed:?}").contains("PORT = 9999"),
            "the list carries the setting: {listed:?}"
        );
        let read = server
            .config(Parameters(ConfigRequest {
                action: "get".to_string(),
                key:    Some("port".to_string()),
                value:  None
            }))
            .await
            .expect("get answers");
        assert!(
            format!("{read:?}").contains("PORT = 9999"),
            "get reads any case: {read:?}"
        );
        server
            .config(Parameters(ConfigRequest {
                action: "set".to_string(),
                key:    Some("PORT".to_string()),
                value:  Some("8731".to_string())
            }))
            .await
            .expect("set answers");
        let after = read_to_string(&file).expect("read back");
        assert!(
            after.contains("PORT=8731"),
            "the set lands in the file: {after}"
        );
        unsafe { remove_var("XENON_CONFIG") };
    }

    #[test]
    fn the_log_filter_keeps_a_level_and_drops_the_noise() {
        let raw = concat!(
            "2026-12-16T12:53:51.997854218+07:00 stdout F INFO:     169.254.2.1:59640 - \"GET /v1/models HTTP/1.1\" 200 OK\n",
            "2026-12-16T12:53:51.000000000+07:00 stdout F ERROR: something failed\n",
            "2026-12-16T12:53:51.000000000+07:00 stdout F WARNING: low memory\n",
            "2026-12-16T12:53:46.155294346+07:00 stderr F halogen: oom_score_adj 200 -> 500: if the host runs out of memory"
        );
        let errors = select_log_lines(raw, Some("error")).expect("the error level");
        assert!(errors.contains("ERROR: something failed"));
        assert!(!errors.contains("low memory"));
        let warned = select_log_lines(raw, Some("warn")).expect("the warn level");
        assert!(warned.contains("low memory"));
        assert!(warned.contains("ERROR"));
        assert!(!warned.contains("oom_score_adj"));
        assert!(!warned.contains("200 OK"));
        let every = select_log_lines(raw, None).expect("no filter");
        assert!(every.contains("oom_score_adj"));
        assert!(select_log_lines(raw, Some("loud")).is_err());
    }
}
