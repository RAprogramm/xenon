// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The hands the voice assistant reaches for: the models, the knowledge
//! base, the local web search, the image model, the machine, and the voice.

use std::{
    env::var,
    fmt::Write as _,
    fs::{create_dir_all, write},
    time::{SystemTime, UNIX_EPOCH}
};

use serde_json::{Value, json};

use crate::{
    cli::output::info,
    control::apply_report,
    error::AppResult,
    http::client_with_timeout,
    knowledge,
    registry::running_model_name_async,
    voice::{
        agent::{VOICES, models_text},
        image_timeout, web_timeout
    }
};

/// The specs the chat model sees: five hands, read only but for the
/// picture and the voice.
pub(super) fn tool_specs() -> Value {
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
pub(super) fn unpack(call: &Value) -> (String, Value, String) {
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
pub(super) fn brief(arguments: &Value) -> String {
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
pub(super) async fn execute(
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
pub(super) async fn machine_text(arguments: &Value) -> String {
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
pub(super) async fn apply_command(command: crate::control::Command) -> Result<(), String> {
    tokio::task::spawn_blocking(move || apply_report(&command))
        .await
        .map_err(|error| error.to_string())?
}

/// The spoken verdict of one machine action, true to the executor's answer.
pub(super) fn verdict(action: &str, model: Option<&str>, outcome: Result<(), String>) -> String {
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
pub(super) fn status_text(running: Option<String>) -> String {
    running.map_or_else(
        || "The server runs no model.".to_string(),
        |name| format!("The server serves {name}.")
    )
}

/// The knowledge base answer: search, read, or list.
pub(super) fn docs_text(query: Option<&str>, page: Option<&str>) -> String {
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
pub(super) async fn web_text(port: u16, api_key: &str, chat_id: &str, query: &str) -> String {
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
pub(super) async fn image_text(port: u16, api_key: &str, prompt: &str) -> String {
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
pub(super) fn decode_png(encoded: &str) -> Result<Vec<u8>, ()> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| ())
}

/// The file the rendered picture lands in.
pub(super) fn save_picture(bytes: &[u8]) -> AppResult<std::path::PathBuf> {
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
pub(super) fn switch_voice(preset: &str, spoken_voice: &mut String) -> String {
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
