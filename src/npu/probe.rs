// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! NPU probe — live API calls to measure model performance.

use crate::{
    config::Config,
    error::{AppError, AppResult},
    npu::manifest::load_manifest,
    server::{resident_sidecars, server_answers}
};

/// One measured NPU model probe.
#[derive(Debug)]
pub struct ProbeRow {
    /// The model id.
    pub model:      String,
    /// The route the probe called, empty when no probe exists for the task.
    pub route:      String,
    /// How long the call took, in milliseconds.
    pub elapsed_ms: u128,
    /// The answer, or why the call failed.
    pub note:       String
}

/// What probing the resident NPU models found.
#[derive(Debug)]
pub enum ProbeOutcome {
    /// The server holds no NPU model.
    NoResident,
    /// One measured row per resident model.
    Rows(Vec<ProbeRow>)
}

/// Probe NPU models with live API calls.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn probe_npu_models(config: &Config) -> AppResult<ProbeOutcome> {
    let port = config.server_port();
    let api_key = config.api_key_or_empty();
    if !server_answers(port, &api_key).await? {
        return Err(AppError::Generic {
            message: format!(
                "The server answers nothing on port {port}. Start it first: `xenon model use`"
            )
        });
    }
    let sides = resident_sidecars(config).await?;
    if sides.is_empty() {
        return Ok(ProbeOutcome::NoResident);
    }
    let manifest = load_manifest(config).await?;
    let tasks_map: std::collections::HashMap<_, _> = manifest
        .models
        .iter()
        .map(|(id, m)| (id.clone(), m.task.clone()))
        .collect();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(180))
        .build()?;
    let mut rows = Vec::with_capacity(sides.len());
    for mid in sides {
        let task = tasks_map.get(&mid).cloned().unwrap_or_default();
        let (route, payload, content_type, body) = build_probe_request(&mid, &task);
        if route.is_empty() {
            rows.push(ProbeRow {
                model:      mid,
                route:      String::new(),
                elapsed_ms: 0,
                note:       "no probe for this kind yet".to_string()
            });
            continue;
        }
        let start = std::time::Instant::now();
        let result =
            make_probe_call(&client, port, &api_key, &route, payload, content_type, body).await;
        rows.push(ProbeRow {
            model: mid,
            route,
            elapsed_ms: start.elapsed().as_millis(),
            note: result.unwrap_or_else(|error| error.to_string())
        });
    }
    Ok(ProbeOutcome::Rows(rows))
}

fn build_probe_request(
    model: &str,
    task: &str
) -> (
    String,
    Option<serde_json::Value>,
    Option<String>,
    Option<Vec<u8>>
) {
    match task {
        "decision" => (
            "/v1/systemone".to_string(),
            Some(serde_json::json!({
                "model": model,
                "state": "The router dropped again.",
                "questions": { "hw": { "type": "noul", "instructions": "Is this about hardware?" } }
            })),
            Some("application/json".to_string()),
            None
        ),
        "embedding" => (
            "/v1/embeddings".to_string(),
            Some(serde_json::json!({ "model": model, "input": ["the fabric clock"] })),
            Some("application/json".to_string()),
            None
        ),
        "score" => (
            "/v1/rerank".to_string(),
            Some(serde_json::json!({
                "model": model,
                "query": "fabric clock",
                "documents": ["hold the clock", "the GPU has compute units"]
            })),
            Some("application/json".to_string()),
            None
        ),
        "classify" => (
            "/v1/moderations".to_string(),
            Some(serde_json::json!({ "model": model, "input": ["How do I bake bread?"] })),
            Some("application/json".to_string()),
            None
        ),
        "generate" => (
            "/v1/chat/completions".to_string(),
            Some(serde_json::json!({
                "model": model,
                "max_tokens": 24,
                "messages": [{ "role": "user", "content": "Say only: ready" }]
            })),
            Some("application/json".to_string()),
            None
        ),
        "transcribe" => {
            let wav = generate_silent_wav(1);
            let boundary = "halogenprobe";
            let body = format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=model\r\n\r\n{model}\r\n\
                 --{boundary}\r\nContent-Disposition: form-data; name=file; filename=t.wav\r\n\
                 Content-Type: audio/wav\r\n\r\n"
            );
            let mut full_body = body.into_bytes();
            full_body.extend_from_slice(&wav);
            let tail = format!("\r\n--{boundary}--\r\n");
            full_body.extend_from_slice(tail.as_bytes());
            (
                "/v1/audio/transcriptions".to_string(),
                None,
                Some(format!("multipart/form-data; boundary={boundary}")),
                Some(full_body)
            )
        }
        "speak" => (
            "/v1/audio/speech".to_string(),
            Some(serde_json::json!({ "model": model, "input": "Ready.", "voice": "ryan" })),
            Some("application/json".to_string()),
            None
        ),
        "image" => (
            "/v1/images/generations".to_string(),
            Some(
                serde_json::json!({ "model": model, "prompt": "a flat circle", "size": "256x256", "n": 1 })
            ),
            Some("application/json".to_string()),
            None
        ),
        _ => (String::new(), None, None, None)
    }
}

fn generate_silent_wav(seconds: u32) -> Vec<u8> {
    let rate = 16_000_u32;
    let samples = rate.saturating_mul(seconds);
    let bytes = samples.saturating_mul(2);
    let data = vec![0_u8; bytes as usize];
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&36_u32.saturating_add(bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&rate.saturating_mul(2).to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&bytes.to_le_bytes());
    wav.extend_from_slice(&data);
    wav
}

async fn make_probe_call(
    client: &reqwest::Client,
    port: u16,
    api_key: &str,
    route: &str,
    payload: Option<serde_json::Value>,
    content_type: Option<String>,
    body: Option<Vec<u8>>
) -> AppResult<String> {
    let url = format!("http://127.0.0.1:{port}{route}");
    let mut req = client.post(&url);
    if !api_key.is_empty() {
        req = req.header("Authorization", format!("Bearer {api_key}"));
    }
    if let Some(ct) = content_type {
        req = req.header("Content-Type", ct);
    }
    if let Some(body) = body {
        req = req.body(body);
    } else if let Some(payload) = payload {
        req = req.json(&payload);
    }
    let response = req.send().await?;
    let status = response.status();
    let body = response.bytes().await?;
    if !status.is_success() {
        let text = String::from_utf8_lossy(&body);
        let snippet: String = text.chars().take(120).collect();
        return Err(AppError::Generic {
            message: format!("the server answered {status}: {snippet}")
        });
    }
    Ok(format_response_body(route, &body))
}

fn format_response_body(route: &str, body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    if route.ends_with("speech")
        || route.ends_with("generations")
        || route.ends_with("transcriptions")
    {
        format!("{} bytes", body.len())
    } else {
        text.split_whitespace()
            .take(60)
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_silent_wav() {
        let wav = generate_silent_wav(1);
        assert!(wav.len() > 44);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
    }

    #[test]
    fn test_build_probe_request() {
        let (route, payload, ct, body) = build_probe_request("test-model", "embedding");
        assert_eq!(route, "/v1/embeddings");
        assert!(payload.is_some());
        assert!(body.is_none());
        assert_eq!(ct, Some("application/json".to_string()));
    }
}
