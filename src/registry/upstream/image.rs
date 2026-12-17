// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Reading the registry side of the upstream at runtime: the image tags,
//! versions, labels and environment.

use std::collections::BTreeMap;

use super::{
    http_client,
    model::{IMAGE_HOST, IMAGE_REPO_PATH}
};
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
            message: "the registry handed out no token".to_string()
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

/// Read the version one image tag carries.
///
/// # Arguments
///
/// * `client` — HTTP client to use.
/// * `tag` — tag to read, or `None` for the newest one.
///
/// # Returns
///
/// The version, or `None` when the tag carries none.
pub async fn fetch_image_version(
    client: &reqwest::Client,
    tag: Option<&str>
) -> AppResult<Option<String>> {
    let Some(config) = fetch_image_config(client, tag).await? else {
        return Ok(None);
    };
    Ok(config
        .labels
        .get("org.opencontainers.image.version")
        .cloned())
}

/// Read the default environment one image tag ships with.
///
/// # Arguments
///
/// * `client` — HTTP client to use.
/// * `tag` — tag to read, or `None` for the newest one.
///
/// # Returns
///
/// The environment variables, empty when the tag carries none.
pub async fn fetch_image_env(
    client: &reqwest::Client,
    tag: Option<&str>
) -> AppResult<BTreeMap<String, String>> {
    let Some(config) = fetch_image_config(client, tag).await? else {
        return Ok(BTreeMap::new());
    };
    Ok(config.env)
}

/// Labels and environment one image tag carries.
#[derive(Debug, Default)]
struct ImageConfig {
    labels: BTreeMap<String, String>,
    env:    BTreeMap<String, String>
}

/// Read the labels and environment out of a configuration blob.
fn config_fields(blob: &serde_json::Value) -> ImageConfig {
    let labels = blob
        .get("config")
        .and_then(|value| value.get("Labels"))
        .and_then(|value| value.as_object())
        .map_or_else(BTreeMap::new, |values| {
            values
                .iter()
                .filter_map(|(key, value)| {
                    value.as_str().map(|text| (key.clone(), text.to_string()))
                })
                .collect()
        });

    let env = blob
        .get("config")
        .and_then(|value| value.get("Env"))
        .and_then(|value| value.as_array())
        .map_or_else(BTreeMap::new, |values| {
            values
                .iter()
                .filter_map(|value| value.as_str())
                .filter_map(|entry| entry.split_once('='))
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect()
        });

    ImageConfig {
        labels,
        env
    }
}

/// The digest a manifest names for its configuration blob.
fn config_digest(manifest: &serde_json::Value) -> AppResult<String> {
    manifest
        .get("config")
        .and_then(|value| value.get("digest"))
        .and_then(|value| value.as_str())
        .map(String::from)
        .ok_or_else(|| AppError::NetworkError {
            message: "the registry manifest names no configuration".to_string()
        })
}

/// Read the configuration of one image tag.
///
/// # Arguments
///
/// * `client` — HTTP client to use.
/// * `tag` — tag to read, or `None` for the newest one.
///
/// # Returns
///
/// The configuration, or `None` when the registry does not publish one.
async fn fetch_image_config(
    client: &reqwest::Client,
    tag: Option<&str>
) -> AppResult<Option<ImageConfig>> {
    let token = fetch_registry_token(client).await?;
    let tag = tag.unwrap_or("latest");
    let url = format!("https://{IMAGE_HOST}/v2/{IMAGE_REPO_PATH}/manifests/{tag}");

    let manifest: serde_json::Value = client
        .get(&url)
        .bearer_auth(&token)
        .header("Accept", MANIFEST_ACCEPT)
        .send()
        .await?
        .json()
        .await?;

    let Ok(digest) = config_digest(&manifest) else {
        return Ok(None);
    };

    let blob_url = format!("https://{IMAGE_HOST}/v2/{IMAGE_REPO_PATH}/blobs/{digest}");
    let blob: serde_json::Value = client
        .get(&blob_url)
        .bearer_auth(&token)
        .send()
        .await?
        .json()
        .await?;

    Ok(Some(config_fields(&blob)))
}

/// The manifest types the registry accepts when reading an image.
const MANIFEST_ACCEPT: &str = "application/vnd.oci.image.index.v1+json, \
application/vnd.oci.image.manifest.v1+json, \
application/vnd.docker.distribution.manifest.list.v2+json, \
application/vnd.docker.distribution.manifest.v2+json";

/// Read the version an image reference points at in the registry.
///
/// # Arguments
///
/// * `image` — image reference, for example `ghcr.io/owner/name:0.1.0`.
///
/// # Returns
///
/// The version the image carries.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn resolve_image_version(image: &str) -> AppResult<String> {
    let (host, repo, tag) = split_image_reference(image)?;
    let client = http_client()?;

    let manifest_url = format!("https://{host}/v2/{repo}/manifests/{tag}");
    let response = client
        .get(&manifest_url)
        .header("Accept", MANIFEST_ACCEPT)
        .send()
        .await?;

    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        let challenge = response
            .headers()
            .get("www-authenticate")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let token = fetch_challenge_token(&client, &host, &repo, &challenge).await?;
        let manifest: serde_json::Value = client
            .get(&manifest_url)
            .bearer_auth(&token)
            .header("Accept", MANIFEST_ACCEPT)
            .send()
            .await?
            .json()
            .await?;
        return version_from_manifest(&client, &host, &repo, &token, &manifest).await;
    }

    let manifest: serde_json::Value = response.json().await?;
    let token = fetch_challenge_token(&client, &host, &repo, "").await?;
    version_from_manifest(&client, &host, &repo, &token, &manifest).await
}

/// Read the version out of a manifest and the configuration it points at.
///
/// # Arguments
///
/// * `client` — HTTP client to use.
/// * `host` — registry host.
/// * `repo` — repository path on that host.
/// * `token` — token the registry accepts.
/// * `manifest` — manifest the registry answered with.
///
/// # Returns
///
/// The version the image carries.
async fn version_from_manifest(
    client: &reqwest::Client,
    host: &str,
    repo: &str,
    token: &str,
    manifest: &serde_json::Value
) -> AppResult<String> {
    let config = fetch_blob_config(client, host, repo, token, manifest)
        .await?
        .ok_or_else(|| AppError::NetworkError {
            message: "the registry manifest names no configuration".to_string()
        })?;
    config
        .labels
        .get("org.opencontainers.image.version")
        .cloned()
        .ok_or_else(|| AppError::NetworkError {
            message: "the image configuration names no version".to_string()
        })
}

/// Fetch and parse the config blob referenced by a manifest.
///
/// # Arguments
///
/// * `client` — HTTP client to use.
/// * `host` — registry host.
/// * `repo` — repository path on that host.
/// * `token` — token the registry accepts.
/// * `manifest` — manifest the registry answered with.
///
/// # Returns
///
/// The parsed config (labels and env), or `None` when the manifest names no
/// config.
async fn fetch_blob_config(
    client: &reqwest::Client,
    host: &str,
    repo: &str,
    token: &str,
    manifest: &serde_json::Value
) -> AppResult<Option<ImageConfig>> {
    let digest = config_digest(manifest)?;

    let blob_url = format!("https://{host}/v2/{repo}/blobs/{digest}");
    let blob: serde_json::Value = client
        .get(&blob_url)
        .bearer_auth(token)
        .send()
        .await?
        .json()
        .await?;

    Ok(Some(config_fields(&blob)))
}

/// Read the token a registry asks for.
///
/// # Arguments
///
/// * `client` — HTTP client to use.
/// * `host` — registry host.
/// * `repo` — repository path on that host.
/// * `challenge` — the `WWW-Authenticate` header the registry answered with.
///
/// # Returns
///
/// The token the registry accepts.
async fn fetch_challenge_token(
    client: &reqwest::Client,
    host: &str,
    repo: &str,
    challenge: &str
) -> AppResult<String> {
    let realm =
        challenge_value(challenge, "realm").unwrap_or_else(|| format!("https://{host}/token"));
    let service = challenge_value(challenge, "service").unwrap_or_else(|| host.to_string());
    let scope =
        challenge_value(challenge, "scope").unwrap_or_else(|| format!("repository:{repo}:pull"));

    let url = format!("{realm}?service={service}&scope={scope}");
    let payload: serde_json::Value = client.get(&url).send().await?.json().await?;
    extract_token(&payload)
}

/// One value out of a `WWW-Authenticate` header.
///
/// # Arguments
///
/// * `challenge` — the header value.
/// * `key` — name of the value to read.
///
/// # Returns
///
/// The value, or `None` when the header does not carry it.
fn challenge_value(challenge: &str, key: &str) -> Option<String> {
    let marker = format!("{key}=\"");
    let start = challenge.find(&marker)? + marker.len();
    let rest = &challenge[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// Split an image reference into host, repository and tag.
///
/// # Arguments
///
/// * `image` — image reference.
///
/// # Returns
///
/// The three parts of the reference.
fn split_image_reference(image: &str) -> AppResult<(String, String, String)> {
    let (rest, tag) = image
        .rsplit_once(':')
        .ok_or_else(|| AppError::InvalidArgument {
            details: format!("image reference {image} names no tag")
        })?;
    let (host, repo) = rest
        .split_once('/')
        .ok_or_else(|| AppError::InvalidArgument {
            details: format!("image reference {image} names no repository")
        })?;
    Ok((host.to_string(), repo.to_string(), tag.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_split_image_reference() {
        let (host, repo, tag) =
            split_image_reference("ghcr.io/peonist-ai/halogen-flash-server:0.22.3").unwrap();
        assert_eq!(host, "ghcr.io");
        assert_eq!(repo, "peonist-ai/halogen-flash-server");
        assert_eq!(tag, "0.22.3");
    }

    #[test]
    fn test_split_image_reference_without_tag() {
        assert!(split_image_reference("ghcr.io/owner/name").is_err());
    }

    #[test]
    fn test_challenge_value() {
        let challenge = "Bearer realm=\"https://ghcr.io/token\",service=\"ghcr.io\",scope=\"repository:o/n:pull\"";
        assert_eq!(
            challenge_value(challenge, "realm"),
            Some("https://ghcr.io/token".to_string())
        );
        assert_eq!(challenge_value(challenge, "missing"), None);
    }
}
