// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The models of the machine over the Model Context Protocol.
//!
//! `xenon mcp` serves every specialized model of the machine as a tool an
//! agent can call by task: images, speech in and out, embeddings, rerank,
//! decisions, moderation. The tools carry the descriptions of
//! `catalog`, so the agent picks the right model on its own, and the
//! calls land on the local Halogen Flash server, which runs the models.

pub mod client;
mod config_tool;
mod events_tool;
mod logs_tool;
mod requests;
mod tools;

use std::sync::Arc;

pub use requests::{
    ConfigRequest, DecideRequest, DocsRequest, EmbedRequest, EventsRequest, ImageRequest,
    LogsRequest, ModerateRequest, Nothing, RerankRequest, RouteRequest, SpeakRequest,
    TranscribeRequest
};
use rmcp::{
    handler::server::router::tool::ToolRouter, model::ServerCapabilities, service::ServiceExt,
    tool_handler
};

use crate::{cli::output::info, config::Config, error::AppError};

/// The MCP server the agent talks to.
#[derive(Debug, Clone)]
pub struct McpServer {
    local:       Arc<client::LocalServer>,
    config:      Arc<Config>,
    tool_router: ToolRouter<Self>
}

/// The lint below fires inside the code the `tool_handler` macro writes,
/// not in this file; the trait method it generates has no await, and that
/// is the macro's choice, not ours.
#[allow(clippy::unused_async_trait_impl)]
#[tool_handler(router = self.tool_router)]
impl rmcp::ServerHandler for McpServer {
    fn get_info(&self) -> rmcp::model::InitializeResult {
        let mut info = rmcp::model::InitializeResult::new(
            ServerCapabilities::builder().enable_tools().build()
        );
        info.server_info = rmcp::model::Implementation::new("xenon", env!("CARGO_PKG_VERSION"));
        info.instructions = Some(
            "This server exposes the specialized models of the local Halogen Flash \
             machine as tools. Call models first when a task may fit a specialized \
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
pub(super) fn tool_error(
    what: &str,
    error: &AppError,
    request: &serde_json::Value
) -> rmcp::ErrorData {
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

/// Run the MCP server over the standard streams, the way an MCP client
/// spawns this command.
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
    tracing::info!("the MCP server takes the standard input and answers on it");
    let reason = McpServer::new(config)
        .serve((tokio::io::stdin(), crate::protocol::ProtocolStream::take()?))
        .await
        .map_err(|error| crate::error::AppError::Generic {
            message: format!("The MCP server failed to start: {error}")
        })?
        .waiting()
        .await
        .map_err(|error| crate::error::AppError::Generic {
            message: format!("The MCP server failed: {error}")
        })?;
    info(&format!("The MCP server stopped: {reason:?}"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{
        env::{remove_var, set_var},
        fs::{read_to_string, remove_file, write},
        sync::{Arc, Mutex}
    };

    use base64::Engine;
    use rmcp::handler::server::wrapper::Parameters;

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

    fn server_at(port: u16) -> McpServer {
        McpServer::new(&Config {
            port: Some(port),
            ..Config::default()
        })
    }

    /// A package of one kind and a config that names it at the mock port.
    fn package_config(kind: &str, port: u16) -> (tempfile::TempDir, Config) {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        write(
            dir.path().join("model.json"),
            format!(
                r#"{{"model": {{"id": "pkg-{kind}"}}, "services": {{"main": {{"kind": "{kind}"}}}}}}"#
            ),
        )
        .expect("the manifest");
        let config = Config {
            port: Some(port),
            halogen_checkpoint: Some(dir.path().display().to_string()),
            ..Config::default()
        };
        (dir, config)
    }

    /// A mock server that records the body of every request it receives.
    fn capturing_server() -> (MockServer, Arc<Mutex<Vec<Vec<u8>>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let capture = Arc::clone(&seen);
        let server = MockServer::start(move |route, body| {
            capture.lock().expect("the capture").push(body.to_vec());
            tools_responder(route, body)
        });
        (server, seen)
    }

    /// The body the tools sent on their first request.
    fn first_body(seen: &Mutex<Vec<Vec<u8>>>) -> String {
        String::from_utf8_lossy(&seen.lock().expect("the capture")[0]).into_owned()
    }

    /// Remove the WAV file a speak answer wrote, so the test leaves nothing.
    fn drop_the_wav(reply: &rmcp::model::CallToolResult) {
        let Some(path) = reply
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
        else {
            return;
        };
        let _ = remove_file(&path);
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

    #[tokio::test]
    async fn the_speech_tool_names_the_package_it_serves_under() {
        let (server, seen) = capturing_server();
        let (_dir, config) = package_config("speech", server.port);
        let reply = McpServer::new(&config)
            .speak(Parameters(SpeakRequest {
                text:  "hello".to_string(),
                voice: None
            }))
            .await
            .expect("the speech tool answers");
        drop_the_wav(&reply);
        assert!(
            first_body(&seen).contains("pkg-speech"),
            "the request names the package: {}",
            first_body(&seen)
        );
    }

    #[tokio::test]
    async fn a_package_of_another_kind_leaves_the_sidecar_id_on_the_route() {
        let (server, seen) = capturing_server();
        let (_dir, config) = package_config("text", server.port);
        let reply = McpServer::new(&config)
            .speak(Parameters(SpeakRequest {
                text:  "hello".to_string(),
                voice: None
            }))
            .await
            .expect("the speech tool answers");
        drop_the_wav(&reply);
        assert!(
            first_body(&seen).contains("qwen3-tts-0.6b-customvoice"),
            "the sidecar id stands for another kind: {}",
            first_body(&seen)
        );
    }

    #[tokio::test]
    async fn the_transcription_tool_names_the_recognition_package() {
        let (server, seen) = capturing_server();
        let (_dir, config) = package_config("recognition", server.port);
        let dir = tempfile::TempDir::new().expect("the work dir");
        let recording = dir.path().join("test.wav");
        write(&recording, b"RIFFmock").expect("the recording");
        McpServer::new(&config)
            .transcribe(Parameters(TranscribeRequest {
                path:     recording.to_string_lossy().to_string(),
                language: None
            }))
            .await
            .expect("the transcription tool answers");
        assert!(
            first_body(&seen).contains("pkg-recognition"),
            "the request names the package: {}",
            first_body(&seen)
        );
    }

    #[tokio::test]
    async fn the_image_tool_names_the_image_package() {
        let (server, seen) = capturing_server();
        let (_dir, config) = package_config("image", server.port);
        McpServer::new(&config)
            .generate_image(Parameters(ImageRequest {
                prompt: "a cat in a helmet".to_string(),
                size:   None
            }))
            .await
            .expect("the image tool answers");
        assert!(
            first_body(&seen).contains("pkg-image"),
            "the request names the package: {}",
            first_body(&seen)
        );
    }

    #[tokio::test]
    async fn a_refusal_from_the_server_travels_back_with_its_words() {
        let server = MockServer::start_status(|route, body| {
            if route.contains("/v1/audio/speech") {
                (
                    400,
                    br#"{"error":{"message":"'pkg' makes audio: use POST /v1/audio/speech","type":"invalid_request_error","param":null,"code":null}}"#
                        .to_vec()
                )
            } else {
                (200, tools_responder(route, body))
            }
        });
        let (_dir, config) = package_config("text", server.port);
        let error = McpServer::new(&config)
            .speak(Parameters(SpeakRequest {
                text:  "hello".to_string(),
                voice: None
            }))
            .await
            .expect_err("the refusal travels back");
        let message = format!("{error:?}");
        assert!(
            message.contains("use POST /v1/audio/speech"),
            "the refusal names the route: {message}"
        );
    }

    #[tokio::test]
    async fn a_transcription_refusal_travels_back_with_its_words() {
        let server = MockServer::start_status(|route, body| {
            if route.contains("/v1/audio/transcriptions") {
                (
                    400,
                    br#"{"error":{"message":"no audio recognition/transcription model is loaded on this server","type":"invalid_request_error","param":null,"code":null}}"#
                        .to_vec()
                )
            } else {
                (200, tools_responder(route, body))
            }
        });
        let dir = tempfile::TempDir::new().expect("the work dir");
        let recording = dir.path().join("test.wav");
        write(&recording, b"RIFFmock").expect("the recording");
        let error = server_at(server.port)
            .transcribe(Parameters(TranscribeRequest {
                path:     recording.to_string_lossy().to_string(),
                language: None
            }))
            .await
            .expect_err("the refusal travels back");
        let message = format!("{error:?}");
        assert!(
            message.contains("no audio recognition/transcription model is loaded"),
            "{message}"
        );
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
    async fn the_models_tool_names_the_http_address() {
        let server = mock_server();
        let answer = server_at(server.port).models(Parameters(Nothing {})).await;
        assert!(
            answer.contains(&format!("http://127.0.0.1:{}", server.port)),
            "the address is named: {answer}"
        );
        assert!(
            answer.to_ascii_lowercase().contains("code"),
            "the code hint is there: {answer}"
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
        let tools = server_at(server.port);
        let embedded = tools
            .embed(Parameters(EmbedRequest {
                input: vec!["one".to_string(), "two".to_string()]
            }))
            .await
            .expect("embedded");
        assert!(format!("{embedded:?}").contains("embedding"));
        let ranked = tools
            .rerank(Parameters(RerankRequest {
                query:     "how".to_string(),
                documents: vec!["a".to_string()],
                top_n:     Some(1)
            }))
            .await
            .expect("ranked");
        assert!(format!("{ranked:?}").contains("relevance_score"));
        let moderated = tools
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
        let tools = server_at(server.port);
        let listed = tools
            .route(Parameters(RouteRequest {
                path: "/v1/models".to_string(),
                body: None
            }))
            .await
            .expect("the route call answers");
        let text = format!("{listed:?}");
        assert!(text.contains("HTTP 200"), "the status is named: {text}");
        assert!(text.contains("mock-model"), "the body rides along: {text}");
        let replied = tools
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
        let server = McpServer::new(&config);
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
}
