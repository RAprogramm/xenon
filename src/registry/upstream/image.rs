// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Reading the registry side of the upstream at runtime: the image tags.

use super::model::{IMAGE_HOST, IMAGE_REPO_PATH};
use crate::error::{AppError, AppResult};

/// Read every tag the image repository publishes.
///
/// # Arguments
///
/// * `client` — HTTP client to use.
///
/// # Returns
///
/// The tags, without the digest references.
pub async fn fetch_image_tags(client: &reqwest::Client) -> AppResult<Vec<String>> {
    let token = fetch_registry_token(client).await?;
    let url = format!("https://{IMAGE_HOST}/v2/{IMAGE_REPO_PATH}/tags/list?n=1000");
    let payload: serde_json::Value = client
        .get(&url)
        .bearer_auth(token)
        .send()
        .await?
        .json()
        .await?;

    let tags = payload
        .get("tags")
        .and_then(|value| value.as_array())
        .map_or_else(Vec::new, |values| {
            values
                .iter()
                .filter_map(|value| value.as_str())
                .filter(|tag| !tag.starts_with("sha256"))
                .map(String::from)
                .collect()
        });

    Ok(tags)
}

/// Extract a token from a JSON payload.
fn extract_token(payload: &serde_json::Value) -> AppResult<String> {
    payload
        .get("token")
        .and_then(|value| value.as_str())
        .map(String::from)
        .ok_or_else(|| AppError::NetworkError {
            message: "the registry handed out no token".to_string(),
        })
}

/// Read the anonymous token the registry hands out.
async fn fetch_registry_token(client: &reqwest::Client) -> AppResult<String> {
    let url = format!(
        "https://{IMAGE_HOST}/token?service={IMAGE_HOST}&scope=repository:{IMAGE_REPO_PATH}:pull"
    );
    let payload: serde_json::Value = client.get(&url).send().await?.json().await?;
    extract_token(&payload)
}
