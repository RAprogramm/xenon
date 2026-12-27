// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The HTTP calls to the Halogen Flash server on this machine.
//!
//! Every call targets `http://127.0.0.1:{port}` with the configured key,
//! and answers with the JSON the server produces, so the tools stay thin
//! and the server keeps being the one that runs the models.

use std::{fs::read, time::Duration};

use serde_json::Value;

use crate::{
    config::Config,
    error::{AppError, AppResult},
    http::{MULTIPART_BOUNDARY, client_with_timeout, get, multipart, multipart_post}
};

/// How long a request to the server may take; a cold render is slow.
const SERVER_TIMEOUT: Duration = Duration::from_secs(300);

/// The raw answer of a route call, however the server frames it.
#[derive(Debug, Clone)]
pub struct RouteAnswer {
    /// The HTTP status the server answered with.
    pub status:       u16,
    /// The content type of the answer, when the server names one.
    pub content_type: Option<String>,
    /// The bytes of the answer, as they arrived on the wire.
    pub body:         Vec<u8>
}

/// The connection to the local server.
#[derive(Debug, Clone)]
pub struct LocalServer {
    port:    u16,
    api_key: String
}

impl LocalServer {
    /// The connection the configuration points at.
    #[must_use]
    pub fn from_config(config: &Config) -> Self {
        Self {
            port:    config.server_port(),
            api_key: config.api_key_or_empty()
        }
    }

    /// POST a JSON body to a route and return the parsed answer.
    ///
    /// # Errors
    ///
    /// Returns an error when the request fails or the server refuses it.
    pub async fn post_json(&self, route: &str, body: &Value) -> AppResult<Value> {
        let response = self.send_json(route, body).await?;
        Ok(response.json().await?)
    }

    /// POST a JSON body to a route and return the raw answer.
    ///
    /// # Errors
    ///
    /// Returns an error when the request fails or the server refuses it.
    async fn send_json(&self, route: &str, body: &Value) -> AppResult<reqwest::Response> {
        let client = client_with_timeout(SERVER_TIMEOUT)?;
        let mut request = client.post(self.address(route)).json(body);
        if !self.api_key.is_empty() {
            request = request.header("Authorization", format!("Bearer {}", self.api_key));
        }
        let response = request.send().await?;
        if response.status().is_success() {
            Ok(response)
        } else {
            Err(refusal(response).await)
        }
    }

    /// POST a WAV file to a route and return the parsed answer.
    ///
    /// The optional language rides as its own form field, the way the
    /// transcription route takes it.
    ///
    /// # Errors
    ///
    /// Returns an error when the file cannot be read, the request fails, or
    /// the server refuses it.
    pub async fn post_wav(
        &self,
        route: &str,
        model: &str,
        recording: &std::path::Path,
        language: Option<&str>
    ) -> AppResult<Value> {
        let content = read(recording)?;
        let mut body = multipart("model", model, "audio.wav", "audio/wav", &content);
        if let Some(language) = language {
            body.extend_from_slice(format!("--{MULTIPART_BOUNDARY}\r\n").as_bytes());
            body.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"language\"\r\n\r\n{language}\r\n")
                    .as_bytes()
            );
            body.extend_from_slice(format!("--{MULTIPART_BOUNDARY}--\r\n").as_bytes());
        }
        let client = client_with_timeout(SERVER_TIMEOUT)?;
        let request = multipart_post(&client, &self.address(route), body, &self.api_key);
        let response = request.send().await?;
        if response.status().is_success() {
            Ok(response.json().await?)
        } else {
            Err(refusal(response).await)
        }
    }

    /// GET the model ids the server lists.
    ///
    /// # Errors
    ///
    /// Returns an error when the server cannot be asked.
    pub async fn listed_models(&self) -> AppResult<Vec<String>> {
        let client = client_with_timeout(Duration::from_secs(10))?;
        let response = get(&client, &self.address("/v1/models"), &self.api_key).await?;
        let payload: Value = response.error_for_status()?.json().await?;
        let Some(models) = payload.get("data").and_then(Value::as_array) else {
            return Ok(Vec::new());
        };
        Ok(models
            .iter()
            .filter_map(|model| model.get("id").and_then(Value::as_str))
            .map(String::from)
            .collect())
    }

    /// The raw bytes of a binary answer, such as speech audio.
    ///
    /// # Errors
    ///
    /// Returns an error when the request fails or the server refuses it.
    pub async fn post_json_bytes(&self, route: &str, body: &Value) -> AppResult<Vec<u8>> {
        let response = self.send_json(route, body).await?;
        Ok(response.bytes().await?.to_vec())
    }

    /// Call any route of the API with any JSON body, the way code calls it.
    ///
    /// With a body the call POSTs the body as JSON, without one it GETs.
    /// A refusal is an answer like any other: the status and the bytes of
    /// the refusal travel back instead of an error, so the caller decides
    /// what a 404 or a 401 means. Only the transport itself fails.
    ///
    /// # Errors
    ///
    /// Returns an error when the request never reaches the server.
    pub async fn route(&self, path: &str, body: Option<&Value>) -> AppResult<RouteAnswer> {
        let client = client_with_timeout(SERVER_TIMEOUT)?;
        let url = self.address(path);
        let mut request = if body.is_some() {
            client.post(&url)
        } else {
            client.get(&url)
        };
        if !self.api_key.is_empty() {
            request = request.header("Authorization", format!("Bearer {}", self.api_key));
        }
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request.send().await?;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(String::from);
        Ok(RouteAnswer {
            status,
            content_type,
            body: response.bytes().await?.to_vec()
        })
    }

    /// The base address of the local server, the door an agent's code can
    /// call the routes through.
    #[must_use]
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// The address of one route on the local server.
    fn address(&self, route: &str) -> String {
        format!("{}{route}", self.base_url())
    }
}

/// The refusal the server wrote, as an error that carries its own words.
///
/// A 400 from a route that meets a package of another kind names the
/// route the package serves, and those words are what the caller needs:
/// the body travels into the error instead of being dropped. A body that
/// names nothing travels truncated, so a large error page never floods
/// the context.
async fn refusal(response: reqwest::Response) -> AppError {
    let status = response.status().as_u16();
    let body = match response.text().await {
        Ok(body) => body,
        Err(error) => {
            return AppError::Generic {
                message: format!(
                    "the server answered HTTP {status}, and the answer could not be read: \
                     {error}"
                )
            };
        }
    };
    let named = serde_json::from_str::<Value>(&body)
        .ok()
        .and_then(|payload| {
            payload
                .pointer("/error/message")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|message| !message.is_empty())
                .map(str::to_string)
        });
    let detail = named.unwrap_or_else(|| {
        let body = body.trim();
        if body.is_empty() {
            "the answer carried no body".to_string()
        } else {
            let mut head: String = body.chars().take(300).collect();
            if body.chars().count() > 300 {
                head.push('…');
            }
            head
        }
    });
    AppError::Generic {
        message: format!("the server answered HTTP {status}: {detail}")
    }
}
