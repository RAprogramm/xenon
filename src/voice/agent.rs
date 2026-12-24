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

use serde_json::{Value, json};
use xenon_models::catalog::MODELS;

use crate::{
    error::AppResult,
    http::client_with_timeout,
    voice::{chat_timeout, decide_timeout}
};

mod tools;

use tools::{execute, tool_specs, unpack};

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

#[cfg(test)]
mod tests {
    use super::{
        tools::{status_text, verdict},
        *
    };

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
