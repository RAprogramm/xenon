// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Shared HTTP client helpers.

use crate::error::{AppError, AppResult};
use reqwest::Client;
use std::time::Duration;

/// Default timeout for HTTP requests.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);

/// Create a new HTTP client with the default timeout.
///
/// # Errors
///
/// Returns an error when the client cannot be created.
pub fn client() -> AppResult<Client> {
    Client::builder()
        .timeout(DEFAULT_TIMEOUT)
        .build()
        .map_err(|e| AppError::Generic {
            message: format!("failed to create HTTP client: {e}"),
        })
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
            message: format!("failed to create HTTP client: {e}"),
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
    req.send().await.map_err(|e| AppError::Generic {
        message: format!("HTTP request failed: {e}"),
    })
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
    api_key: &str,
) -> AppResult<T> {
    let response = get(client, url, api_key).await?;
    response.json().await.map_err(|e| AppError::Generic {
        message: format!("failed to parse JSON: {e}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_client_creation() {
        let _client = client();
    }
}
