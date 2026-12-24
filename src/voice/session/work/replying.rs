// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The reply side of a session: the routing of one spoken request, the
//! chat request body, and the streaming of the reply as it is spoken.

use std::time::Duration;

use super::super::Session;
use crate::{
    cli::output::warn,
    error::AppResult,
    http::client_with_timeout,
    voice::{
        agent, persist_voice, post,
        text::{ReplyFold, chat_delta, filler}
    }
};

/// How long a chat reply may take.
const CHAT_TIMEOUT: Duration = Duration::from_secs(300);

/// The most a single stream line may hold before it is dropped: an SSE
/// line ends on a newline, so a line past this is a broken stream.
const STREAM_LINE_CAP: usize = 64 * 1024;

impl Session {
    /// Answer one spoken request: the decider routes it, the tool loop or
    /// the plain reply answers it, the answer is spoken, and the voice
    /// switch is kept for the turns that follow.
    ///
    /// The plain reply is spoken sentence by sentence while the model is
    /// still writing it; the tool answer, whole in hand, is spoken after
    /// the voice switch.
    ///
    /// # Errors
    ///
    /// Returns an error when a request to the server fails.
    pub async fn respond(
        &mut self,
        heard: &str,
        history: &[(String, String)],
        forced: bool
    ) -> AppResult<String> {
        let (tool, auto_think) = agent::route(self.port, &self.api_key, heard).await;
        let think = forced || auto_think;
        let mut streamed = false;
        let outcome = if tool {
            agent::respond(
                self.port,
                &self.api_key,
                &self.chat_id,
                &self.voice,
                heard,
                history
            )
            .await?
        } else {
            if think {
                let voice = self.voice.clone();
                self.speak(&voice, filler(self.turns)).await?;
            }
            self.turns += 1;
            streamed = true;
            agent::Outcome {
                text:  self.speak_reply(heard, history, think).await?,
                voice: self.voice.clone()
            }
        };
        let previous = self.voice.clone();
        self.voice = outcome.voice;
        if self.voice != previous {
            let saved = persist_voice(&self.source, &self.voice);
            match saved {
                Ok(()) => {}
                Err(error) => {
                    warn(&format!("The voice switch did not save: {error}"));
                }
            }
        }
        if !streamed {
            self.speak(&self.voice, &outcome.text).await?;
        }
        Ok(outcome.text)
    }

    /// The chat request body: the earlier turns in view, the thinking flag,
    /// and whether the answer streams.
    fn chat_body(
        &self,
        heard: &str,
        history: &[(String, String)],
        think: bool,
        stream: bool
    ) -> serde_json::Value {
        let mut messages = Vec::new();
        for (heard, reply) in history {
            messages.push(serde_json::json!({"role": "user", "content": heard}));
            messages.push(serde_json::json!({"role": "assistant", "content": reply}));
        }
        messages.push(serde_json::json!({"role": "user", "content": heard}));
        serde_json::json!({
            "model": self.chat_id,
            "messages": messages,
            "max_tokens": if think { 4096 } else { 2048 },
            "chat_template_kwargs": {"enable_thinking": think},
            "stream": stream
        })
    }

    /// Ask the model and speak the reply as it arrives, a sentence at a
    /// time: the stream is read as it is written, every whole sentence
    /// goes to the speech model right away, and the first words sound
    /// while the rest of the answer is still being made. Returns the
    /// whole reply, cleaned for speech, for the history.
    ///
    /// # Errors
    ///
    /// Returns an error when the request fails, the stream breaks, or a
    /// sentence fails to render.
    pub async fn speak_reply(
        &self,
        heard: &str,
        history: &[(String, String)],
        think: bool
    ) -> AppResult<String> {
        let client = client_with_timeout(CHAT_TIMEOUT)?;
        let url = format!("http://127.0.0.1:{}/v1/chat/completions", self.port);
        let body = self.chat_body(heard, history, think, true);
        let mut response = post(&client, &url, &self.api_key, &body)
            .await?
            .error_for_status()?;
        let mut fold = ReplyFold::default();
        let mut lines = String::new();
        let mut spoken = String::new();
        let mut barged = false;
        'stream: while let Some(chunk) = response.chunk().await? {
            lines.push_str(&String::from_utf8_lossy(&chunk));
            if lines.len() > STREAM_LINE_CAP {
                lines.clear();
                warn("The stream carried no line ends; the unread tail is dropped.");
            }
            while let Some(end) = lines.find('\n') {
                let line: String = lines.drain(..=end).collect();
                if let Some(delta) = chat_delta(line.trim()) {
                    fold.push(&delta);
                    for sentence in fold.take_sentences() {
                        spoken.push_str(&sentence);
                        spoken.push(' ');
                        self.speak(&self.voice, &sentence).await?;
                        if self.links.as_ref().is_some_and(|links| {
                            links.barge.load(std::sync::atomic::Ordering::Relaxed)
                        }) {
                            barged = true;
                            break 'stream;
                        }
                    }
                }
            }
        }
        let tail = fold.finish();
        if !tail.trim().is_empty() && !barged {
            spoken.push_str(&tail);
            self.speak(&self.voice, &tail).await?;
        }
        Ok(spoken.trim().to_string())
    }
}
