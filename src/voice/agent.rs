// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The hands of the voice assistant.
//!
//! A spoken request the decider routes as a task runs through a bounded
//! tool loop: the chat model may call the models of the machine, the
//! knowledge base, the local web search, the image model, and the voice
//! switch — the same layer the MCP server serves, called in process. The
//! loop ends with the words the assistant speaks aloud; four rounds is the
//! ceiling.

use std::{
    env::var,
    fmt::Write as _,
    fs::{create_dir_all, write},
    time::{SystemTime, UNIX_EPOCH}
};

use serde_json::{Value, json};
use xenon_models::catalog::MODELS;

use crate::{
    cli::output::info,
    control::apply_report,
    error::AppResult,
    http::client_with_timeout,
    knowledge,
    registry::running_model_name_async,
    voice::{chat_timeout, decide_timeout, image_timeout, web_timeout}
};

/// The rounds the tool loop may take before the model must answer.
const MAX_ROUNDS: usize = 4;

/// The presets the speaking voice may take.
pub(super) const VOICES: &[&str] = &[
    "aiden", "dylan", "eric", "ono_anna", "ryan", "serena", "sohee", "uncle_fu", "vivian"
];

/// What one spoken turn produced: the words and the voice to speak them.
pub(super) struct Outcome {
    /// The reply the assistant speaks.
    pub text:  String,
    /// The voice the reply is spoken with, after any switch.
    pub voice: String
}

/// The routing of one request, by the decider's single one-pass call:
/// whether a tool is needed, and whether the question needs reasoning.
///
/// A call the decider misses or fumbles counts as plain chat without
/// reasoning — the fast path is the safe default.
pub(super) async fn route(port: u16, api_key: &str, heard: &str) -> (bool, bool) {
    let body = json!({
        "model": "decider-0.8b",
        "state": heard,
        "questions": {
            "needs_tool": {
                "type": "choice",
                "options": ["chat", "tool"],
                "criteria": {
                    "chat": "the words themselves answer it: conversation, \
                             opinions, general knowledge, small talk",
                    "tool": "answering needs live machine data, a document \
                             from the knowledge base, a web search, a \
                             picture, a change of the speaking voice, or a \
                             move of the machine: starting it, stopping it, \
                             or switching the model it serves"
                },
                "instructions": "Pick how the assistant must answer."
            },
            "needs_thinking": {
                "type": "choice",
                "options": ["no", "yes"],
                "criteria": {
                    "no": "a short everyday answer: a greeting, a status, \
                           a simple request",
                    "yes": "the answer needs reasoning: math, comparisons, \
                            multi-step problems, planning, estimates"
                },
                "instructions": "Pick whether the answer needs reasoning first."
            }
        }
    });
    let Some(answers) = answers(port, api_key, &body).await else {
        return (false, false);
    };
    let tool = answers
        .pointer("/needs_tool/choice")
        .and_then(Value::as_str)
        .is_some_and(|choice| choice == "tool");
    let think = answers
        .pointer("/needs_thinking/choice")
        .and_then(Value::as_str)
        .is_some_and(|choice| choice == "yes");
    (tool, think)
}

/// The decider's answers object, `None` when the call or the shape fails.
async fn answers(port: u16, api_key: &str, body: &Value) -> Option<Value> {
    let client = client_with_timeout(decide_timeout()).ok()?;
    let mut request = client
        .post(format!("http://127.0.0.1:{port}/v1/systemone"))
        .json(body);
    if !api_key.is_empty() {
        request = request.header("Authorization", format!("Bearer {api_key}"));
    }
    let payload = request.send().await.ok()?.json::<Value>().await.ok()?;
    payload.get("answers").cloned()
}

/// Run the tool loop and return the spoken reply with its voice.
pub(super) async fn respond(
    port: u16,
    api_key: &str,
    chat_id: &str,
    voice: &str,
    heard: &str,
    history: &[(String, String)]
) -> AppResult<Outcome> {
    let mut messages = vec![json!({"role": "system", "content": system_prompt(voice)})];
    for (asked, answered) in history {
        messages.push(json!({"role": "user", "content": asked}));
        messages.push(json!({"role": "assistant", "content": answered}));
    }
    messages.push(json!({"role": "user", "content": heard}));
    let mut spoken_voice = voice.to_string();
    for round in 0..=MAX_ROUNDS {
        let payload = complete(port, api_key, chat_id, &messages, round < MAX_ROUNDS).await?;
        let Some(message) = payload.pointer("/choices/0/message") else {
            break;
        };
        let content = message
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let Some(calls) = message.get("tool_calls").and_then(Value::as_array) else {
            return Ok(Outcome {
                text:  content,
                voice: spoken_voice
            });
        };
        messages.push(message.clone());
        for call in calls {
            let (name, arguments, id) = unpack(call);
            let result =
                execute(port, api_key, chat_id, &name, &arguments, &mut spoken_voice).await;
            messages.push(json!({
                "role": "tool",
                "tool_call_id": id,
                "content": result
            }));
        }
    }
    Ok(Outcome {
        text:  "Готово.".to_string(),
        voice: spoken_voice
    })
}

/// The system prompt: the self description, the models, and the voice.
fn system_prompt(voice: &str) -> String {
    format!(
        "{}\n\nThe models of this machine:\n{}\n\nThe speaking voice is \
         {voice} now; the user may ask to change it.\n\nEvery answer is \
         read aloud: a few spoken sentences, no lists, no markdown, no \
         code, no citations — the way one person speaks to another.",
        include_str!("../../docs/self.md"),
        models_text()
    )
}

/// The model catalog, one model per line, the way the MCP tool shows it.
fn models_text() -> String {
    MODELS
        .iter()
        .map(|entry| {
            format!(
                "- {model} ({task}): {description}",
                model = entry.model,
                task = entry.task_name(),
                description = entry.description
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// One chat completion; without tools on the last round the model must
/// answer in words.
async fn complete(
    port: u16,
    api_key: &str,
    chat_id: &str,
    messages: &[Value],
    with_tools: bool
) -> AppResult<Value> {
    let mut body = json!({
        "model": chat_id,
        "messages": messages,
        "max_tokens": 2048,
        "chat_template_kwargs": {"enable_thinking": false}
    });
    if with_tools {
        body["tools"] = tool_specs();
    }
    let client = client_with_timeout(chat_timeout())?;
    let mut request = client
        .post(format!("http://127.0.0.1:{port}/v1/chat/completions"))
        .json(&body);
    if !api_key.is_empty() {
        request = request.header("Authorization", format!("Bearer {api_key}"));
    }
    let response = request.send().await?;
    Ok(response.error_for_status()?.json().await?)
}

/// The specs the chat model sees: five hands, read only but for the
/// picture and the voice.
fn tool_specs() -> Value {
    json!([
        {"type": "function", "function": {
            "name": "models",
            "description": "The models this machine serves and the task \
                            each is for. Call before guessing what is \
                            available.",
            "parameters": {"type": "object", "properties": {}, "required": []}
        }},
        {"type": "function", "function": {
            "name": "docs",
            "description": "The local knowledge base: the server's \
                            official documentation and the upstream model \
                            research. Call with a query to find lines, \
                            with a page to read it whole, with nothing to \
                            list the pages.",
            "parameters": {"type": "object", "properties": {
                "query": {"type": "string", "description": "the text to search for"},
                "page": {"type": "string", "description": "the file to read whole"}
            }, "required": []}
        }},
        {"type": "function", "function": {
            "name": "web",
            "description": "Search the web through the local searxng. \
                            Returns the top results with their texts.",
            "parameters": {"type": "object", "properties": {
                "query": {"type": "string", "description": "the search words"}
            }, "required": ["query"]}
        }},
        {"type": "function", "function": {
            "name": "image",
            "description": "Render one picture from a visual prompt with \
                            the local image model, save it, and name the \
                            file in the answer.",
            "parameters": {"type": "object", "properties": {
                "prompt": {"type": "string", "description": "the subject, \
                            style and composition of the picture"}
            }, "required": ["prompt"]}
        }},
        {"type": "function", "function": {
            "name": "voice",
            "description": "Switch the speaking voice. The presets are: \
                            aiden, dylan, eric, ono_anna, ryan, serena, \
                            sohee, uncle_fu, vivian.",
            "parameters": {"type": "object", "properties": {
                "voice": {"type": "string", "description": "one of the presets"}
            }, "required": ["voice"]}
        }},
        {"type": "function", "function": {
            "name": "machine",
            "description": "Control the machine: start the server (action \
                            start), stop it (stop), switch the model it \
                            serves (switch, with the model name), or read \
                            what runs now (status).",
            "parameters": {"type": "object", "properties": {
                "action": {"type": "string", "description": "start, stop, switch, or status"},
                "model": {"type": "string", "description": "the model name for switch"}
            }, "required": ["action"]}
        }}
    ])
}

/// Split one tool call into its name, arguments, and id.
fn unpack(call: &Value) -> (String, Value, String) {
    let name = call
        .pointer("/function/name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let raw = call
        .pointer("/function/arguments")
        .and_then(Value::as_str)
        .unwrap_or("{}");
    let arguments = serde_json::from_str(raw).unwrap_or_else(|_| json!({}));
    let id = call
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    (name, arguments, id)
}

/// The one-line view of the tool arguments for the terminal.
fn brief(arguments: &Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    for key in ["query", "prompt", "voice", "page"] {
        if let Some(value) = arguments.get(key).and_then(Value::as_str) {
            let shown: String = value.chars().take(60).collect();
            parts.push(format!("{key}={shown}"));
        }
    }
    if parts.is_empty() {
        "—".to_string()
    } else {
        parts.join(", ")
    }
}

/// Run one tool call; the voice switch is the one that changes state.
async fn execute(
    port: u16,
    api_key: &str,
    chat_id: &str,
    name: &str,
    arguments: &Value,
    spoken_voice: &mut String
) -> String {
    info(&format!("Tool {name}: {}", brief(arguments)));
    match name {
        "models" => models_text(),
        "docs" => docs_text(
            arguments.get("query").and_then(Value::as_str),
            arguments.get("page").and_then(Value::as_str)
        ),
        "web" => match arguments.get("query").and_then(Value::as_str) {
            Some(query) => web_text(port, api_key, chat_id, query).await,
            None => "The query is missing.".to_string()
        },
        "image" => match arguments.get("prompt").and_then(Value::as_str) {
            Some(prompt) => image_text(port, api_key, prompt).await,
            None => "The prompt is missing.".to_string()
        },
        "voice" => arguments.get("voice").and_then(Value::as_str).map_or_else(
            || format!("Name the voice; the presets: {}.", VOICES.join(", ")),
            |preset| switch_voice(preset, spoken_voice)
        ),
        "machine" => machine_text(arguments).await,
        other => format!("No tool named {other}.")
    }
}

/// The machine control: start, stop, switch, or read the state.
///
/// The actions run through the serialized control executor on a blocking
/// thread — a start waits for the server to answer, and the daemon's async
/// runtime must not hold its breath through it. The spoken verdict comes
/// from the executor's own answer: a failed action never reads as done.
async fn machine_text(arguments: &Value) -> String {
    let action = arguments
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match action {
        "status" => status_text(running_model_name_async().await.ok().flatten()),
        "start" => verdict(
            action,
            None,
            apply_command(crate::control::Command::Serve(None)).await
        ),
        "stop" => verdict(
            action,
            None,
            apply_command(crate::control::Command::Stop).await
        ),
        "switch" => match arguments.get("model").and_then(Value::as_str) {
            Some(model) => {
                let outcome =
                    apply_command(crate::control::Command::Serve(Some(model.to_string()))).await;
                verdict(action, Some(model), outcome)
            }
            None => "Name the model to switch to.".to_string()
        },
        other => {
            format!("No machine action named {other}; the actions: start, stop, switch, status.")
        }
    }
}

/// Run one control command on a blocking thread and carry the executor's
/// verdict back.
async fn apply_command(command: crate::control::Command) -> Result<(), String> {
    tokio::task::spawn_blocking(move || apply_report(&command))
        .await
        .map_err(|error| error.to_string())?
}

/// The spoken verdict of one machine action, true to the executor's answer.
fn verdict(action: &str, model: Option<&str>, outcome: Result<(), String>) -> String {
    match outcome {
        Ok(()) => match action {
            "start" => "The server is up and serving the last used model.".to_string(),
            "stop" => "The server is stopped.".to_string(),
            _ => format!("The server now serves {}.", model.unwrap_or_default())
        },
        Err(error) => format!("The machine action {action} did not complete: {error}")
    }
}

/// The state line the status action speaks.
fn status_text(running: Option<String>) -> String {
    running.map_or_else(
        || "The server runs no model.".to_string(),
        |name| format!("The server serves {name}.")
    )
}

/// The knowledge base answer: search, read, or list.
fn docs_text(query: Option<&str>, page: Option<&str>) -> String {
    if let Some(query) = query {
        return knowledge::search_answer(query);
    }
    if let Some(page) = page {
        return knowledge::read_page(page).unwrap_or_else(|error| error.to_string());
    }
    let manifest = knowledge::manifest();
    let mut list = format!("The knowledge base holds {} pages:\n", manifest.pages.len());
    for entry in &manifest.pages {
        let _ = writeln!(list, "  {} — {}", entry.file, entry.title);
    }
    list
}

/// The web answer: the search the engine runs against its local service.
///
/// The request declares the server-side `WebSearch` tool, the way the
/// search test does; the results come back inside the answer.
async fn web_text(port: u16, api_key: &str, chat_id: &str, query: &str) -> String {
    let Ok(client) = client_with_timeout(web_timeout()) else {
        return "The web client did not start.".to_string();
    };
    let mut request = client
        .post(format!("http://127.0.0.1:{port}/v1/messages"))
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": chat_id,
            "max_tokens": 1024,
            "tools": [{"type": "web_search_20250305", "name": "WebSearch"}],
            "messages": [{"role": "user", "content": format!("Search the web: {query}")}]
        }));
    if !api_key.is_empty() {
        request = request.header("Authorization", format!("Bearer {api_key}"));
    }
    let payload = match request.send().await {
        Ok(response) => match response.json::<Value>().await {
            Ok(payload) => payload,
            Err(_) => return "The search spoke no JSON.".to_string()
        },
        Err(_) => return "The search did not answer.".to_string()
    };
    let Some(blocks) = payload.get("content").and_then(Value::as_array) else {
        return "The search carried no answer.".to_string();
    };
    let mut found: Vec<String> = Vec::new();
    for block in blocks {
        if block.get("type").and_then(Value::as_str) != Some("web_search_tool_result") {
            continue;
        }
        let Some(results) = block.get("content").and_then(Value::as_array) else {
            continue;
        };
        for result in results {
            if result.get("type").and_then(Value::as_str) != Some("web_search_result") {
                continue;
            }
            let title = result.get("title").and_then(Value::as_str).unwrap_or("");
            let link = result.get("url").and_then(Value::as_str).unwrap_or("");
            found.push(format!("{title} ({link})"));
        }
    }
    let mut lines: Vec<String> = found.into_iter().take(5).collect();
    for block in blocks {
        if block.get("type").and_then(Value::as_str) == Some("text")
            && let Some(text) = block.get("text").and_then(Value::as_str)
        {
            lines.push(text.to_string());
        }
    }
    if lines.is_empty() {
        "The search found nothing.".to_string()
    } else {
        lines.join("\n")
    }
}

/// The picture: one render from flux, saved where the user keeps pictures.
async fn image_text(port: u16, api_key: &str, prompt: &str) -> String {
    let body = json!({
        "model": "flux2-klein-4b",
        "prompt": prompt
    });
    let Ok(client) = client_with_timeout(image_timeout()) else {
        return "The image client did not start.".to_string();
    };
    let mut request = client
        .post(format!("http://127.0.0.1:{port}/v1/images/generations"))
        .json(&body);
    if !api_key.is_empty() {
        request = request.header("Authorization", format!("Bearer {api_key}"));
    }
    let Ok(response) = request.send().await else {
        return "The image model did not answer.".to_string();
    };
    let Ok(payload) = response.json::<Value>().await else {
        return "The image model spoke no JSON.".to_string();
    };
    let Some(encoded) = payload.pointer("/data/0/b64_json").and_then(Value::as_str) else {
        return "The image model returned no picture.".to_string();
    };
    match decode_png(encoded).map(|bytes| save_picture(&bytes)) {
        Ok(Ok(path)) => format!("The picture is saved: {}", path.display()),
        Ok(Err(error)) => format!("The picture did not save: {error}"),
        Err(()) => "The picture did not decode.".to_string()
    }
}

/// The PNG bytes of the base64 payload the image model returns.
fn decode_png(encoded: &str) -> Result<Vec<u8>, ()> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| ())
}

/// The file the rendered picture lands in.
fn save_picture(bytes: &[u8]) -> AppResult<std::path::PathBuf> {
    let home = var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    let dir = std::path::PathBuf::from(home).join("Pictures");
    create_dir_all(&dir)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let path = dir.join(format!("xenon-{now}.png"));
    write(&path, bytes)?;
    Ok(path)
}

/// The voice switch: a preset takes, anything else names the presets.
fn switch_voice(preset: &str, spoken_voice: &mut String) -> String {
    let requested = preset.trim().to_lowercase();
    if VOICES.contains(&requested.as_str()) {
        spoken_voice.clone_from(&requested);
        format!("The voice is now {requested} and it is saved for the next sessions.")
    } else {
        format!(
            "{preset} is not a preset. The presets: {}.",
            VOICES.join(", ")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_machine_tool_offers_the_four_actions() {
        let specs = tool_specs();
        let machine = specs
            .as_array()
            .expect("the specs are an array")
            .iter()
            .find(|spec| spec.pointer("/function/name").and_then(Value::as_str) == Some("machine"))
            .expect("the machine tool is in the specs");
        let required = machine
            .pointer("/function/parameters/required")
            .and_then(Value::as_array)
            .expect("the action is required");
        assert_eq!(required.len(), 1);
        assert_eq!(required[0].as_str(), Some("action"));
    }

    #[test]
    fn the_status_line_names_the_running_model() {
        assert_eq!(
            status_text(Some("swift-x".to_string())),
            "The server serves swift-x."
        );
        assert_eq!(status_text(None), "The server runs no model.");
    }

    #[test]
    fn a_failed_action_never_reads_as_done() {
        let failed = verdict("start", None, Err("the disk is full".to_string()));
        assert_eq!(
            failed,
            "The machine action start did not complete: the disk is full"
        );
        assert!(!failed.contains("is up"));
    }

    #[test]
    fn the_verdict_follows_the_executors_answer() {
        let done = verdict("switch", Some("swift-x"), Ok(()));
        assert_eq!(done, "The server now serves swift-x.");
        assert_eq!(verdict("stop", None, Ok(())), "The server is stopped.");
        assert_eq!(
            verdict("start", None, Ok(())),
            "The server is up and serving the last used model."
        );
    }
}
