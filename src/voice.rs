// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The voice loop: the microphone in, the speaker out, the Flash model
//! between.
//!
//! The speech models serve on the NPU beside the Flash model, behind the
//! same port: a recording goes to `/v1/audio/transcriptions`, a reply goes
//! out through `/v1/audio/speech`, streamed into the player as it is made.
//! The recording ends on silence, the way a listener would; the devices
//! are captured and played in the process, by `xenon_voice::audio`.

use std::{fs::read, time::Duration};

use tokio::task::JoinHandle;

use crate::{
    config::{Config, fields::try_set_all, loader::rewrite_config_key},
    error::{AppError, AppResult},
    http::{MULTIPART_BOUNDARY, multipart}
};

mod agent;
mod commands;
mod daemon;
mod models;
mod session;
mod text;

pub use commands::{VoiceCommand, run};

/// The voice I/O refusal becomes the error the crate returns.
impl From<xenon_voice::AppError> for AppError {
    fn from(source: xenon_voice::AppError) -> Self {
        Self::Generic {
            message: source.to_string()
        }
    }
}

/// How long a chat reply may take.
const CHAT_TIMEOUT: Duration = Duration::from_secs(300);

/// The timeout the agent loop's chat calls take.
pub(super) const fn chat_timeout() -> Duration {
    CHAT_TIMEOUT
}

/// The timeout the decider's routing call takes.
pub(super) const fn decide_timeout() -> Duration {
    Duration::from_secs(30)
}

/// The timeout one web search takes.
pub(super) const fn web_timeout() -> Duration {
    Duration::from_secs(30)
}

/// The timeout one picture render takes.
pub(super) const fn image_timeout() -> Duration {
    Duration::from_secs(300)
}

/// The value of a blocking task once it returns, naming the task when the
/// join fails.
///
/// # Errors
///
/// Returns an error when the task panicked or was cancelled.
async fn joined<T>(task: JoinHandle<T>, name: &str) -> AppResult<T> {
    task.await.map_err(|error| AppError::Generic {
        message: format!("The {name} failed: {error}")
    })
}

/// The sequence number of the kept diagnostic recordings: the clock's
/// nanoseconds can read the same twice in one process, and the rename then
/// replaces one kept recording with the other.
static KEPT_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The little-endian i16 samples a TTS chunk carries.
fn pcm_of(chunk: &[u8]) -> Vec<i16> {
    let pairs = chunk.len() / 2;
    (0..pairs)
        .map(|index| {
            let byte = index * 2;
            i16::from_le_bytes([chunk[byte], chunk[byte + 1]])
        })
        .collect()
}

/// Save the switched voice into the configuration, so a restart keeps it.
///
/// # Arguments
///
/// * `path` — the settings file the change lands in.
/// * `voice` — the preset the user asked for.
///
/// # Errors
///
/// Returns an error when the file cannot be read or written.
fn persist_voice(path: &std::path::Path, voice: &str) -> AppResult<()> {
    let mut config = Config::load_ignoring_unknown_keys(path)?;
    if !try_set_all(&mut config, "VOICE", voice, &path.display().to_string())? {
        return Err(AppError::Generic {
            message: format!("VOICE names no setting: {voice}")
        });
    }
    rewrite_config_key(path, "VOICE", voice)?;
    Ok(())
}

/// Read the recording and wrap it into the multipart body the server
/// takes; a set language rides as its own field.
fn build_multipart(
    model: &str,
    recording: &std::path::Path,
    language: &str
) -> AppResult<Vec<u8>> {
    let content = read(recording)?;
    let mut body = multipart("model", model, "audio.wav", "audio/wav", &content);
    if !language.is_empty() {
        body.extend_from_slice(format!("--{MULTIPART_BOUNDARY}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"language\"\r\n\r\n{language}\r\n")
                .as_bytes()
        );
        body.extend_from_slice(format!("--{MULTIPART_BOUNDARY}--\r\n").as_bytes());
    }
    Ok(body)
}

/// POST JSON with the bearer key.
async fn post(
    client: &reqwest::Client,
    url: &str,
    api_key: &str,
    body: &serde_json::Value
) -> AppResult<reqwest::Response> {
    let mut request = client.post(url);
    if !api_key.is_empty() {
        request = request.header("Authorization", format!("Bearer {api_key}"));
    }
    Ok(request.json(body).send().await?)
}
