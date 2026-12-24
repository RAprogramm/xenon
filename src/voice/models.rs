// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Which model the server serves: the speech lists it is picked from, the
//! ids it lists, and the refusal for a speech kind nothing serves.

use std::time::Duration;

use crate::{
    error::AppError,
    http::{client_with_timeout, get}
};

/// The speech-to-text model the server serves, in the order preferred.
pub(super) const ASR_MODELS: &[&str] = &["qwen3-asr-0.6b", "qwen3-asr-1.7b"];

/// The text-to-speech model the server serves, in the order preferred.
pub(super) const TTS_MODELS: &[&str] =
    &["qwen3-tts-0.6b-customvoice", "qwen3-tts-1.7b-customvoice"];

/// The ids the server lists, empty when the answer does not parse.
pub(super) async fn listed_models(port: u16, api_key: &str) -> Vec<String> {
    let Ok(client) = client_with_timeout(Duration::from_secs(5)) else {
        return Vec::new();
    };
    let url = format!("http://127.0.0.1:{port}/v1/models");
    let Ok(response) = get(&client, &url, api_key).await else {
        return Vec::new();
    };
    let Ok(payload) = response.json::<serde_json::Value>().await else {
        return Vec::new();
    };
    let Some(models) = payload.get("data").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    models
        .iter()
        .filter_map(|model| model.get("id").and_then(serde_json::Value::as_str))
        .map(String::from)
        .collect()
}

/// The first of the wanted models the server lists.
pub(super) fn pick_model(listed: &[String], wanted: &[&str]) -> Option<String> {
    wanted
        .iter()
        .find(|name| listed.iter().any(|id| id == *name))
        .map(|name| (*name).to_string())
}

/// Whether the id names one of the models the NPU serves.
pub(super) fn speech_model(id: &str) -> bool {
    ASR_MODELS.contains(&id) || TTS_MODELS.contains(&id)
}

/// The error for a speech kind no listed model serves.
pub(super) fn missing_model(name: &str) -> AppError {
    AppError::Generic {
        message: format!(
            "{name} is not served. Add it: xenon config set HALOGEN_NPU_MODELS ...,{name} — then restart the model"
        )
    }
}
