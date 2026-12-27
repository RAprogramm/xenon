// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Speech in and out: the text spoken to a WAV file on this machine, and
//! the WAV recording turned back into text.

use std::{env::temp_dir, fs::write};

use rmcp::model::{CallToolResult, ContentBlock};

use super::served_model_id;
use crate::{
    config::Config,
    mcp::{SpeakRequest, TranscribeRequest, client::LocalServer, tool_error},
    weights::PackageKind
};

/// Speak a text out loud and answer with the path of the WAV file.
///
/// The request names the id the speech route answers as: the Loom speech
/// package when the checkpoint names one, the NPU sidecar otherwise.
///
/// The audio bytes never ride the context: they are written to the temp
/// directory and the answer names where they landed.
pub(super) async fn speak(
    local: &LocalServer,
    config: &Config,
    request: SpeakRequest
) -> Result<CallToolResult, rmcp::ErrorData> {
    let body = serde_json::json!({
        "model": served_model_id(config, PackageKind::Speech, "qwen3-tts-0.6b-customvoice"),
        "input": request.text,
        "voice": request.voice.unwrap_or_else(|| "serena".to_string()),
        "response_format": "wav"
    });
    let audio = local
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

/// Transcribe a WAV recording and answer with the payload of the route.
///
/// The request names the id the transcription route answers as: the Loom
/// recognition package when the checkpoint names one, the NPU sidecar
/// otherwise.
pub(super) async fn transcribe(
    local: &LocalServer,
    config: &Config,
    request: TranscribeRequest
) -> Result<CallToolResult, rmcp::ErrorData> {
    let request_body = serde_json::json!({"path": request.path});
    let payload = local
        .post_wav(
            "/v1/audio/transcriptions",
            &served_model_id(config, PackageKind::Recognition, "qwen3-asr-0.6b"),
            std::path::Path::new(&request.path),
            request.language.as_deref()
        )
        .await
        .map_err(|error| tool_error("the transcription model refused", &error, &request_body))?;
    Ok(CallToolResult::success(vec![ContentBlock::json(payload)?]))
}
