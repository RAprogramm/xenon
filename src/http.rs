// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Shared HTTP client helpers.

use std::time::Duration;

use reqwest::Client;

use crate::error::{AppError, AppResult};

/// Default timeout for HTTP requests.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);

/// Create a new HTTP client with the default timeout.
///
/// # Errors
///
/// Returns an error when the client cannot be created.
pub fn client() -> AppResult<Client> {
    client_with_timeout(DEFAULT_TIMEOUT)
}

/// Create a new HTTP client with a custom timeout.
///
/// # Errors
///
/// Returns an error when the client cannot be created.
pub fn client_with_timeout(timeout: Duration) -> AppResult<Client> {
    Client::builder()
        .timeout(timeout)
        .build()
        .map_err(|e| AppError::Generic {
            message: format!("failed to create HTTP client: {e}")
        })
}

/// Make a GET request with optional Bearer token.
///
/// # Errors
///
/// Returns an error when the request fails.
pub async fn get(client: &Client, url: &str, api_key: &str) -> AppResult<reqwest::Response> {
    let mut req = client.get(url);
    if !api_key.is_empty() {
        req = req.header("Authorization", format!("Bearer {api_key}"));
    }
    Ok(req.send().await?)
}

/// Make a GET request and check if the response is successful.
///
/// # Errors
///
/// Returns an error when the request fails.
pub async fn get_ok(client: &Client, url: &str, api_key: &str) -> AppResult<bool> {
    get(client, url, api_key)
        .await
        .map(|r| r.status().is_success())
}

/// Make a GET request and parse the JSON response.
///
/// # Errors
///
/// Returns an error when the request fails or the response is not valid JSON.
pub async fn get_json<T: serde::de::DeserializeOwned>(
    client: &Client,
    url: &str,
    api_key: &str
) -> AppResult<T> {
    let response = get(client, url, api_key).await?;
    response.json().await.map_err(|e| AppError::Generic {
        message: format!("failed to parse JSON: {e}")
    })
}

/// Make a POST request with a JSON body and check if the response is
/// successful.
///
/// # Errors
///
/// Returns an error when the request fails.
pub async fn post_json_ok(
    client: &Client,
    url: &str,
    api_key: &str,
    body: &serde_json::Value
) -> AppResult<bool> {
    let mut req = client.post(url);
    if !api_key.is_empty() {
        req = req.header("Authorization", format!("Bearer {api_key}"));
    }
    let response = req.json(body).send().await?;
    Ok(response.status().is_success())
}

/// The text of the first choice a chat completion answers with, empty when
/// the answer carries none.
///
/// # Errors
///
/// Returns an error when the response is an error status or its body is not
/// valid JSON.
pub async fn chat_content(response: reqwest::Response) -> AppResult<String> {
    let payload: serde_json::Value = response.error_for_status()?.json().await?;
    Ok(payload
        .pointer("/choices/0/message/content")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string())
}

/// The id of the first model the server reports on `/v1/models`.
///
/// The answer is `None` when the server does not answer successfully or names
/// no model.
///
/// # Arguments
///
/// * `port` — the port the server answers on.
/// * `api_key` — the key the request carries, empty when the server needs none.
///
/// # Errors
///
/// Returns an error when the request fails or the body is not valid JSON.
pub async fn first_model_id(port: u16, api_key: &str) -> AppResult<Option<String>> {
    let client = client()?;
    let url = format!("http://127.0.0.1:{port}/v1/models");
    let response = get(&client, &url, api_key).await?;
    if !response.status().is_success() {
        return Ok(None);
    }
    let json: serde_json::Value = response.json().await?;
    Ok(json
        .get("data")
        .and_then(|value| value.as_array())
        .and_then(|array| array.first())
        .and_then(|model| model.get("id"))
        .and_then(|id| id.as_str())
        .map(String::from))
}

/// The boundary of the multipart bodies this crate builds.
pub const MULTIPART_BOUNDARY: &str = "xenon-multipart-form";

/// A multipart POST to the server, carrying the key when there is one.
pub fn multipart_post(
    client: &Client,
    url: &str,
    body: Vec<u8>,
    api_key: &str
) -> reqwest::RequestBuilder {
    let mut request = client
        .post(url)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={MULTIPART_BOUNDARY}")
        )
        .body(body);
    if !api_key.is_empty() {
        request = request.header("Authorization", format!("Bearer {api_key}"));
    }
    request
}

/// Build a two-field multipart body: one named field and one file.
///
/// # Arguments
///
/// * `field` — the name of the first form field.
/// * `value` — the value of the first form field.
/// * `filename` — the name the file carries in the form.
/// * `kind` — the content type of the file.
/// * `content` — the bytes of the file.
///
/// # Returns
///
/// The body bytes, ready to send with the `multipart/form-data` content
/// type and [`MULTIPART_BOUNDARY`].
#[must_use]
pub fn multipart(field: &str, value: &str, filename: &str, kind: &str, content: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{MULTIPART_BOUNDARY}\r\n").as_bytes());
    body.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"{field}\"\r\n\r\n{value}\r\n").as_bytes()
    );
    body.extend_from_slice(format!("--{MULTIPART_BOUNDARY}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n\
             Content-Type: {kind}\r\n\r\n"
        )
        .as_bytes()
    );
    body.extend_from_slice(content);
    body.extend_from_slice(format!("\r\n--{MULTIPART_BOUNDARY}--\r\n").as_bytes());
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_client_creation() {
        let _client = client();
    }
}
