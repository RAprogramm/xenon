// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Upstream discovery for images and models.
//!
//! The upstream author publishes the facts this crate needs: image tags in
//! GHCR, file lists with sizes and checksums on Hugging Face, and the model
//! details in the upstream documentation. This module reads those sources at
//! runtime, keeps the answer in a local cache, and falls back to the snapshot
//! embedded at build time when the network is unreachable.
//!
//! ```no_run
//! # async fn demo() -> Result<(), xenon::error::AppError> {
//! let registry = xenon::registry::upstream::refresh().await?;
//! println!("{} models known", registry.models.len());
//! # Ok(())
//! # }
//! ```

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{OnceLock, RwLock},
    time::{SystemTime, UNIX_EPOCH}
};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
/// Image repository published by the upstream author.
pub const IMAGE_REPOSITORY: &str = "ghcr.io/peonist-ai/halogen-flash-server";
/// Host serving that repository.
const IMAGE_HOST: &str = "ghcr.io";
/// Repository path on that host.
const IMAGE_REPO_PATH: &str = "peonist-ai/halogen-flash-server";
/// Root of the Hugging Face model API.
const HF_API: &str = "https://huggingface.co/api/models";
/// Root of the upstream documentation.
const DOCS_ROOT: &str =
    "https://raw.githubusercontent.com/peonist-ai/halogen-flash-server/main/docs";
/// How long a cached answer stays fresh.
const CACHE_TTL_SECS: u64 = 24 * 60 * 60;
/// Snapshot captured at build time.
const EMBEDDED_SNAPSHOT: &str = include_str!("upstream_snapshot.json");
/// Model keys and the upstream page that describes each of them.
const MODEL_PAGES: &[(&str, &str, &str)] = &[
    ("qwen", "Qwen3.8-Flash-Next", "getting-started"),
    ("qwen27b", "Qwen3.8-27B", "qwen3.8-27b"),
    ("qwen4-35b", "Qwen4-35B-A3B", "qwen4-35b-a3b"),
    ("inkling", "Inkling-2-Mini", "inkling-preview"),
    ("flint", "Flint", "flint-preview")
];

/// One file in a weights repository.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpstreamFile {
    /// Path inside the repository.
    pub path:   String,
    /// Size in bytes.
    pub size:   u64,
    /// SHA256 of the file, when the repository publishes one.
    pub sha256: Option<String>
}

/// What the upstream publishes about one model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpstreamModel {
    /// Registry key of the model.
    pub key:         String,
    /// Human-readable name.
    pub label:       String,
    /// Weights repository on Hugging Face.
    pub hf_repo:     String,
    /// Image tag the model runs in, when it has one of its own.
    pub image_tag:   Option<String>,
    /// Checkpoint file the model runs.
    pub checkpoint:  Option<String>,
    /// Context length in tokens.
    pub context:     Option<u64>,
    /// Model name the engine serves when the model runs alone.
    pub serve_model: Option<String>,
    /// Files the weights repository carries.
    pub files:       Vec<UpstreamFile>
}

impl UpstreamModel {
    /// Size of one file in the weights repository.
    ///
    /// # Arguments
    ///
    /// * `path` — path of the file inside the repository.
    ///
    /// # Returns
    ///
    /// The size in bytes, or `None` when the repository does not carry the
    /// file.
    #[must_use]
    pub fn file_size(&self, path: &str) -> Option<u64> {
        self.files
            .iter()
            .find(|file| file.path == path)
            .map(|file| file.size)
    }

    /// SHA256 of one file in the weights repository.
    ///
    /// # Arguments
    ///
    /// * `path` — path of the file inside the repository.
    ///
    /// # Returns
    ///
    /// The checksum, or `None` when the repository does not publish one.
    #[must_use]
    pub fn file_sha256(&self, path: &str) -> Option<String> {
        self.files
            .iter()
            .find(|file| file.path == path)
            .and_then(|file| file.sha256.clone())
    }

    /// File whose name ends with the given suffix.
    ///
    /// # Arguments
    ///
    /// * `suffix` — ending of the file name, for example `-v2.hgn`.
    ///
    /// # Returns
    ///
    /// The matching file, or `None` when the repository carries no such file.
    #[must_use]
    pub fn file_by_suffix(&self, suffix: &str) -> Option<&UpstreamFile> {
        self.files.iter().find(|file| file.path.ends_with(suffix))
    }

    /// Total size of the weights repository in bytes.
    #[must_use]
    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }

    /// Reports whether every published file sits in the folder at its size.
    ///
    /// A folder where each file carries the size the catalog gives it holds a
    /// complete download. A smaller or missing file means an interrupted one.
    ///
    /// # Arguments
    ///
    /// * `dir` — the folder that holds the weights.
    #[must_use]
    pub fn files_complete(&self, dir: &std::path::Path) -> bool {
        self.files.iter().all(|file| {
            dir.join(&file.path)
                .metadata()
                .is_ok_and(|meta| meta.len() == file.size)
        })
    }
}

/// What the upstream publishes about the images.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpstreamImage {
    /// Repository the images live in.
    pub repository: String,
    /// Every tag the repository publishes.
    pub tags:       Vec<String>,
    /// Version the newest stable image carries.
    pub version:    Option<String>,
    /// Default environment the newest stable image ships with.
    pub env:        BTreeMap<String, String>
}

/// Everything the upstream publishes, gathered in one place.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpstreamRegistry {
    /// When the answer was gathered, in seconds since the Unix epoch.
    pub fetched_at: u64,
    /// Image facts.
    pub image:      UpstreamImage,
    /// Model facts, keyed by registry key.
    pub models:     BTreeMap<String, UpstreamModel>
}

impl UpstreamRegistry {
    /// Model facts for one key.
    ///
    /// # Arguments
    ///
    /// * `key` — registry key of the model.
    ///
    /// # Returns
    ///
    /// The model facts, or `None` when the upstream does not publish them.
    #[must_use]
    pub fn model(&self, key: &str) -> Option<&UpstreamModel> {
        self.models.get(key)
    }

    /// Newest tag with the given suffix.
    ///
    /// # Arguments
    ///
    /// * `suffix` — ending of the tag, for example `-inkling-preview`.
    ///
    /// # Returns
    ///
    /// The tag, or `None` when the repository publishes no such tag.
    #[must_use]
    pub fn latest_tag_with_suffix(&self, suffix: &str) -> Option<String> {
        newest_tag(&self.image.tags, |tag| tag.ends_with(suffix)).map(str::to_string)
    }

    /// Newest stable version the repository publishes.
    #[must_use]
    pub fn latest_stable_version(&self) -> Option<String> {
        newest_stable_tag(&self.image.tags).map(str::to_string)
    }
}

/// The newest tag a predicate accepts, by version order.
///
/// The registry does not promise an order for the tag list, so the newest
/// tag is the one with the highest version, not the first one listed.
///
/// # Arguments
///
/// * `tags` — every tag the repository publishes.
/// * `keep` — tells the tags the answer is chosen from from the rest.
///
/// # Returns
///
/// The newest tag the predicate accepts, or `None` when it accepts none.
fn newest_tag(tags: &[String], keep: impl Fn(&str) -> bool) -> Option<&str> {
    tags.iter()
        .filter(|tag| keep(tag.as_str()))
        .max_by_key(|tag| version_key(tag))
        .map(String::as_str)
}

/// The newest stable tag, by version order.
///
/// # Arguments
///
/// * `tags` — every tag the repository publishes.
///
/// # Returns
///
/// The newest stable tag, or `None` when the repository publishes none.
fn newest_stable_tag(tags: &[String]) -> Option<&str> {
    newest_tag(tags, is_stable_tag)
}

/// Numeric parts of a tag, used to order versions.
fn version_key(tag: &str) -> Vec<u64> {
    tag.split('.')
        .map(|part| {
            part.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse::<u64>()
                .unwrap_or(0)
        })
        .collect()
}

/// Whether a tag names a stable release rather than a preview.
fn is_stable_tag(tag: &str) -> bool {
    !tag.contains("preview") && tag.chars().next().is_some_and(|c| c.is_ascii_digit())
}

/// Global holder of the current answer.
fn holder() -> &'static RwLock<UpstreamRegistry> {
    static HOLDER: OnceLock<RwLock<UpstreamRegistry>> = OnceLock::new();
    HOLDER.get_or_init(|| RwLock::new(initial_registry()))
}

/// The answer the crate works with right now.
#[must_use]
pub fn current() -> UpstreamRegistry {
    holder()
        .read()
        .map_or_else(|_| initial_registry(), |registry| registry.clone())
}

/// Model facts the crate works with right now.
#[must_use]
pub fn current_model(key: &str) -> Option<UpstreamModel> {
    current().models.get(key).cloned()
}

/// Replace the answer the crate works with.
fn store(registry: UpstreamRegistry) {
    if let Ok(mut guard) = holder().write() {
        *guard = registry;
    }
}

/// The registry the crate starts with: the cache when it is readable, the
/// embedded snapshot otherwise.
fn initial_registry() -> UpstreamRegistry {
    if let Some(cached) = load_cache() {
        return cached;
    }

    match embedded() {
        Ok(snapshot) => snapshot,
        Err(error) => {
            crate::cli::output::warn(&format!(
                "The upstream snapshot inside this binary is unusable: {error}"
            ));
            empty_registry()
        }
    }
}

/// The snapshot embedded at build time.
///
/// # Errors
///
/// Returns an error when the embedded snapshot does not parse.
pub fn embedded() -> AppResult<UpstreamRegistry> {
    serde_json::from_str(EMBEDDED_SNAPSHOT).map_err(|error| AppError::Generic {
        message: format!("the embedded upstream snapshot does not parse: {error}")
    })
}

/// An empty registry, used when even the snapshot cannot be read.
fn empty_registry() -> UpstreamRegistry {
    UpstreamRegistry {
        fetched_at: 0,
        image:      UpstreamImage {
            repository: IMAGE_REPOSITORY.to_string(),
            tags:       Vec::new(),
            version:    None,
            env:        BTreeMap::new()
        },
        models:     BTreeMap::new()
    }
}

/// Directory the cache lives in.
fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join(".cache")))
        .unwrap_or_else(|| PathBuf::from(".cache"))
        .join("halogen-flash")
}

/// Path of the cache file.
fn cache_path() -> PathBuf {
    cache_dir().join("upstream-registry.json")
}

/// Read the cached answer.
#[must_use]
pub fn load_cache() -> Option<UpstreamRegistry> {
    let content = std::fs::read_to_string(cache_path()).ok()?;
    serde_json::from_str(&content).ok()
}

/// What the upstream registry says about the engine image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineUpdate {
    /// The configured image is the newest the registry publishes.
    Current,
    /// The registry publishes a newer image; the text names it and the command.
    Available(String),
    /// The registry was not asked recently enough to tell.
    NotChecked
}

impl EngineUpdate {
    /// The verdict text, when an update is available.
    #[must_use]
    pub fn available(self) -> Option<String> {
        match self {
            Self::Available(text) => Some(text),
            Self::Current | Self::NotChecked => None
        }
    }
}

/// The engine update the upstream registry carries over the configured image.
///
/// The cache must be fresh: a stale cache would answer from old data, so the
/// answer says it was not checked instead of claiming the image is current.
///
/// # Arguments
///
/// * `config` — the configuration the image reference comes from.
#[must_use]
pub fn engine_update(config: &crate::config::Config) -> EngineUpdate {
    let Some(cached) = fresh_cache() else {
        return EngineUpdate::NotChecked;
    };
    let Some(image) = config.halogen_image.as_deref() else {
        return EngineUpdate::NotChecked;
    };
    let Some(current) = crate::config::images::image_version_local(image)
        .ok()
        .or_else(|| crate::config::images::image_version(image).ok())
    else {
        return EngineUpdate::NotChecked;
    };
    let Some(latest) = cached.latest_stable_version() else {
        return EngineUpdate::NotChecked;
    };

    if crate::config::images::version_compare(&latest, &current) > 0 {
        EngineUpdate::Available(format!(
            "{latest} available — run `xenon upgrade --engine` to update"
        ))
    } else {
        EngineUpdate::Current
    }
}

/// Whether a registry cache file exists at all.
#[must_use]
pub fn cache_exists() -> bool {
    cache_path().is_file()
}

/// Whether the cached answer is still fresh, and the cached registry if it is.
#[must_use]
pub fn fresh_cache() -> Option<UpstreamRegistry> {
    let registry = load_cache()?;
    if now_secs().saturating_sub(registry.fetched_at) <= CACHE_TTL_SECS {
        Some(registry)
    } else {
        None
    }
}

/// Whether the cached answer is still fresh.
#[must_use]
pub fn cache_is_fresh() -> bool {
    fresh_cache().is_some()
}

/// Write the answer to the cache.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn save_cache(registry: &UpstreamRegistry) -> AppResult<()> {
    let path = cache_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(registry)?;
    std::fs::write(path, json)?;
    Ok(())
}

/// Current time in seconds since the Unix epoch.
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

/// Gather everything the upstream publishes and keep it for later.
///
/// The cache answers first when it is fresh. Otherwise the upstream is read
/// and the answer is written to the cache. A failure keeps the previous
/// answer, so an offline machine still works.
///
/// # Returns
///
/// The gathered registry.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn refresh() -> AppResult<UpstreamRegistry> {
    if let Some(cached) = fresh_cache() {
        store(cached.clone());
        return Ok(cached);
    }

    let client = http_client()?;

    let tags = fetch_image_tags(&client).await?;
    let newest = newest_stable_tag(&tags);
    let version = fetch_image_version(&client, newest).await?;
    let env = fetch_image_env(&client, newest).await?;

    let mut models = BTreeMap::new();
    let mut incomplete = false;
    for (key, label, page) in MODEL_PAGES {
        match fetch_model(&client, key, label, page, &tags).await {
            Ok(model) => {
                models.insert((*key).to_string(), model);
            }
            Err(error) => {
                incomplete = true;
                crate::cli::output::warn(&format!(
                    "The catalog has no entry for {key} right now: {error}"
                ));
            }
        }
    }

    let previous = load_cache();
    if incomplete && let Some(cached) = &previous {
        for (key, model) in &cached.models {
            models.entry(key.clone()).or_insert_with(|| model.clone());
        }
    }
    let fetched_at = if incomplete {
        previous.map_or(0, |cached| cached.fetched_at)
    } else {
        now_secs()
    };

    let registry = UpstreamRegistry {
        fetched_at,
        image: UpstreamImage {
            repository: IMAGE_REPOSITORY.to_string(),
            tags,
            version,
            env
        },
        models
    };

    let _ = save_cache(&registry);
    store(registry.clone());
    Ok(registry)
}

/// Fetch the model catalog the upstream account publishes.
///
/// # Returns
///
/// The repository ids the account publishes, in the order the service lists
/// them.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn fetch_catalog() -> AppResult<Vec<String>> {
    let client = http_client()?;

    let response = client
        .get(format!("{HF_API}?author=peonist-ai"))
        .send()
        .await?;

    let entries: Vec<serde_json::Value> = response.json().await?;
    let catalog = entries
        .iter()
        .filter_map(|entry| entry.get("modelId").and_then(|value| value.as_str()))
        .map(String::from)
        .collect();

    Ok(catalog)
}

/// Read one model from the upstream documentation and the weights repository.
///
/// # Arguments
///
/// * `client` — HTTP client to use.
/// * `key` — registry key of the model.
/// * `label` — human-readable name.
/// * `page` — upstream documentation page describing the model.
/// * `tags` — image tags the repository publishes.
///
/// # Returns
///
/// The model facts.
async fn fetch_model(
    client: &reqwest::Client,
    key: &str,
    label: &str,
    page: &str,
    tags: &[String]
) -> AppResult<UpstreamModel> {
    let url = format!("{DOCS_ROOT}/{page}.md");
    let text = client.get(&url).send().await?.text().await?;

    let hf_repo = find_hf_repo(&text).ok_or_else(|| AppError::NetworkError {
        message: format!("no weights repository in {page}.md")
    })?;

    let files = fetch_hf_files(client, &hf_repo).await?;
    let separate_image = text.contains("separate image tag");
    let mut image_tag = find_image_tag(&text);
    if separate_image {
        if let Some(tag) = find_preview_suffix(&text) {
            image_tag = newest_tag(tags, |candidate| candidate.ends_with(&tag))
                .map(str::to_string)
                .or(image_tag);
        }
    } else {
        image_tag = None;
    }

    Ok(UpstreamModel {
        key: key.to_string(),
        label: label.to_string(),
        hf_repo,
        image_tag,
        checkpoint: find_checkpoint(&text),
        context: find_context(&text),
        serve_model: find_serve_model(&text),
        files
    })
}

/// Read the file list of one weights repository.
///
/// # Arguments
///
/// * `client` — HTTP client to use.
/// * `repo` — repository on Hugging Face.
///
/// # Returns
///
/// The files the repository carries.
async fn fetch_hf_files(client: &reqwest::Client, repo: &str) -> AppResult<Vec<UpstreamFile>> {
    let url = format!("{HF_API}/{repo}?blobs=true");
    let payload: serde_json::Value = client.get(&url).send().await?.json().await?;

    let siblings = payload
        .get("siblings")
        .and_then(|value| value.as_array())
        .ok_or_else(|| AppError::ParseError {
            message: format!("no file list for {repo}")
        })?;

    let mut files = Vec::with_capacity(siblings.len());
    for sibling in siblings {
        let Some(path) = sibling.get("rfilename").and_then(|value| value.as_str()) else {
            continue;
        };
        let lfs = sibling.get("lfs");
        let size = lfs
            .and_then(|value| value.get("size"))
            .and_then(serde_json::Value::as_u64)
            .or_else(|| sibling.get("size").and_then(serde_json::Value::as_u64))
            .unwrap_or(0);
        let sha256 = lfs
            .and_then(|value| value.get("sha256"))
            .and_then(|value| value.as_str())
            .or_else(|| {
                lfs.and_then(|value| value.get("oid"))
                    .and_then(|v| v.as_str())
            })
            .map(String::from);
        files.push(UpstreamFile {
            path: path.to_string(),
            size,
            sha256
        });
    }

    Ok(files)
}

/// Read every tag the image repository publishes.
///
/// # Arguments
///
/// * `client` — HTTP client to use.
///
/// # Returns
///
/// The tags, without the digest references.
async fn fetch_image_tags(client: &reqwest::Client) -> AppResult<Vec<String>> {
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

/// Create the HTTP client used for registry requests.
fn http_client() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .user_agent("halogen-flash-registry/1.0")
        .build()
        .map_err(AppError::from)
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
async fn fetch_image_version(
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
async fn fetch_image_env(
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
    let accept = "application/vnd.oci.image.index.v1+json, \
application/vnd.oci.image.manifest.v1+json, \
application/vnd.docker.distribution.manifest.list.v2+json, \
application/vnd.docker.distribution.manifest.v2+json";
    let url = format!("https://{IMAGE_HOST}/v2/{IMAGE_REPO_PATH}/manifests/{tag}");

    let manifest: serde_json::Value = client
        .get(&url)
        .bearer_auth(&token)
        .header("Accept", accept)
        .send()
        .await?
        .json()
        .await?;

    let Some(digest) = manifest
        .get("config")
        .and_then(|value| value.get("digest"))
        .and_then(|value| value.as_str())
    else {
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

    Ok(Some(ImageConfig {
        labels,
        env
    }))
}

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

    let accept = "application/vnd.oci.image.index.v1+json, \
application/vnd.oci.image.manifest.v1+json, \
application/vnd.docker.distribution.manifest.list.v2+json, \
application/vnd.docker.distribution.manifest.v2+json";

    let manifest_url = format!("https://{host}/v2/{repo}/manifests/{tag}");
    let response = client
        .get(&manifest_url)
        .header("Accept", accept)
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
            .header("Accept", accept)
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
    let digest = manifest
        .get("config")
        .and_then(|value| value.get("digest"))
        .and_then(|value| value.as_str())
        .ok_or_else(|| AppError::NetworkError {
            message: "the registry manifest names no configuration".to_string()
        })?;

    let blob_url = format!("https://{host}/v2/{repo}/blobs/{digest}");
    let blob: serde_json::Value = client
        .get(&blob_url)
        .bearer_auth(token)
        .send()
        .await?
        .json()
        .await?;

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

    Ok(Some(ImageConfig {
        labels,
        env
    }))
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

/// Find the weights repository the upstream names.
///
/// # Arguments
///
/// * `text` — upstream documentation text.
///
/// # Returns
///
/// The repository, or `None` when the text names none.
fn find_hf_repo(text: &str) -> Option<String> {
    let mut candidates: Vec<String> = Vec::new();

    let mut rest = text;
    while let Some(position) = rest.find("huggingface.co/") {
        let after = &rest[position + "huggingface.co/".len()..];
        let end = ident_prefix_len(after, true);
        candidates.push(after[..end].trim_end_matches('/').to_string());
        rest = &after[end..];
    }

    for marker in [
        "hf download ",
        "huggingface-cli download ",
        "HALOGEN_DOWNLOAD="
    ] {
        let mut search = text;
        while let Some(position) = search.find(marker) {
            let after = &search[position + marker.len()..];
            let end = ident_prefix_len(after, true);
            candidates.push(after[..end].to_string());
            search = &after[end..];
        }
    }

    candidates
        .into_iter()
        .filter(|candidate| candidate.contains('/'))
        .filter(|candidate| !candidate.ends_with(IMAGE_REPO_PATH))
        .find(|candidate| candidate.contains("halogen") || candidate.contains("flint"))
}

/// Find the checkpoint file the upstream names.
///
/// # Arguments
///
/// * `text` — upstream documentation text.
///
/// # Returns
///
/// The file name, or `None` when the text names none.
fn find_checkpoint(text: &str) -> Option<String> {
    for line in text.lines() {
        if line.starts_with('|')
            && line.contains("the checkpoint")
            && let Some(name) = backticked_name(line)
        {
            return Some(name);
        }
    }

    if let Some(name) = after_marker(text, "HALOGEN_CHECKPOINT=/models/") {
        return Some(name);
    }

    let folder_marker = "into `~/halogen-models/";
    if let Some(position) = text.find(folder_marker) {
        let after = &text[position + folder_marker.len()..];
        let end = after.find('`').unwrap_or(after.len());
        let name = after[..end].to_string();
        if !name.is_empty() {
            return Some(name);
        }
    }

    None
}

/// Read the first name in backticks.
///
/// # Arguments
///
/// * `text` — text to read.
///
/// # Returns
///
/// The name, or `None` when the text carries none.
fn backticked_name(text: &str) -> Option<String> {
    let start = text.find('`')? + 1;
    let rest = &text[start..];
    let end = rest.find('`')?;
    Some(rest[..end].to_string())
}

/// Read the token that follows a marker.
///
/// # Arguments
///
/// * `text` — text to read.
///
/// Extract the length of the prefix until a non-identifier character.
///
/// Identifier characters are ASCII alphanumeric, `-`, `_`, `.`. If
/// `allow_slash` is true, `/` is also allowed (for repo paths).
fn ident_prefix_len(s: &str, allow_slash: bool) -> usize {
    s.find(|character: char| {
        !character.is_ascii_alphanumeric()
            && character != '-'
            && character != '_'
            && character != '.'
            && !(allow_slash && character == '/')
    })
    .unwrap_or(s.len())
}

/// * `marker` — marker to look for.
///
/// # Returns
///
/// The token, or `None` when the text carries none.
fn after_marker(text: &str, marker: &str) -> Option<String> {
    let position = text.find(marker)? + marker.len();
    let rest = &text[position..];
    let end = ident_prefix_len(rest, false);
    let value = &rest[..end];
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

/// Find the context length the upstream names.
///
/// # Arguments
///
/// * `text` — upstream documentation text.
///
/// # Returns
///
/// The context length in tokens, or `None` when the text names none.
fn find_context(text: &str) -> Option<u64> {
    if let Some(position) = text.find("-token context") {
        let before = &text[..position];
        let digits: String = before
            .chars()
            .rev()
            .take_while(|character| character.is_ascii_digit() || *character == ',')
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if let Ok(value) = digits.replace(',', "").parse::<u64>() {
            return Some(value);
        }
    }

    if let Some(position) = text.find("up to ") {
        let rest = &text[position + "up to ".len()..];
        let digits: String = rest
            .chars()
            .take_while(|character| character.is_ascii_digit() || *character == ',')
            .collect();
        if let Ok(value) = digits.replace(',', "").parse::<u64>() {
            return Some(value);
        }
    }

    None
}

/// Find the model name the engine serves when a model runs alone.
///
/// # Arguments
///
/// * `text` — upstream documentation text.
///
/// # Returns
///
/// The model name, or `None` when the text names none.
fn find_serve_model(text: &str) -> Option<String> {
    after_marker(text, "HALOGEN_SERVE_MODEL=")
}

/// Find the image tag the upstream names.
///
/// # Arguments
///
/// * `text` — upstream documentation text.
///
/// # Returns
///
/// The tag, or `None` when the text names none.
fn find_image_tag(text: &str) -> Option<String> {
    let marker = format!("{IMAGE_REPOSITORY}:");
    let position = text.find(&marker)? + marker.len();
    let rest = &text[position..];
    let end = ident_prefix_len(rest, false);
    let tag = &rest[..end];
    if tag.is_empty() {
        None
    } else {
        Some(tag.to_string())
    }
}

/// Find the preview suffix an image tag ends with.
///
/// # Arguments
///
/// * `text` — upstream documentation text.
///
/// # Returns
///
/// The suffix, for example `-inkling-preview`, or `None` when the text names
/// none.
fn find_preview_suffix(text: &str) -> Option<String> {
    let tag = find_image_tag(text)?;
    let position = tag.find('-')?;
    let suffix = tag[position..].to_string();
    if suffix.contains("preview") {
        Some(suffix)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version_key_orders_versions() {
        let mut tags = vec![
            "0.9.0".to_string(),
            "0.22.3".to_string(),
            "0.10.0".to_string(),
        ];
        tags.sort_by_key(|tag| version_key(tag));
        assert_eq!(tags, vec!["0.9.0", "0.10.0", "0.22.3"]);
    }

    #[test]
    fn test_version_key_reads_preview_tags() {
        let mut tags = [
            "0.18.14-flint-preview".to_string(),
            "0.21.0-flint-preview".to_string()
        ];
        tags.sort_by_key(|tag| version_key(tag));
        assert_eq!(tags[1], "0.21.0-flint-preview");
    }

    #[test]
    fn test_stable_tag_detection() {
        assert!(is_stable_tag("0.22.3"));
        assert!(!is_stable_tag("0.21.0-flint-preview"));
        assert!(!is_stable_tag("latest"));
    }

    fn two_file_model() -> UpstreamModel {
        UpstreamModel {
            key:         "test-model".to_string(),
            label:       "Test".to_string(),
            hf_repo:     "owner/test".to_string(),
            image_tag:   None,
            checkpoint:  None,
            context:     None,
            serve_model: None,
            files:       vec![
                UpstreamFile {
                    path:   "checkpoint.hgn".to_string(),
                    size:   4,
                    sha256: None
                },
                UpstreamFile {
                    path:   "tokenizer/tok.json".to_string(),
                    size:   2,
                    sha256: None
                },
            ]
        }
    }

    #[test]
    fn files_complete_needs_every_file_at_its_size() {
        let dir = tempfile::tempdir().unwrap();
        let model = two_file_model();
        std::fs::create_dir_all(dir.path().join("tokenizer")).unwrap();
        std::fs::write(dir.path().join("checkpoint.hgn"), b"1234").unwrap();
        assert!(!model.files_complete(dir.path()));
        std::fs::write(dir.path().join("tokenizer/tok.json"), b"ab").unwrap();
        assert!(model.files_complete(dir.path()));
        std::fs::write(dir.path().join("checkpoint.hgn"), b"123").unwrap();
        assert!(!model.files_complete(dir.path()));
    }

    #[test]
    fn only_an_available_update_carries_text() {
        assert_eq!(EngineUpdate::Current.available(), None);
        assert_eq!(EngineUpdate::NotChecked.available(), None);
        assert_eq!(
            EngineUpdate::Available("0.24.0 available".to_string()).available(),
            Some("0.24.0 available".to_string())
        );
    }

    #[test]
    fn test_find_hf_repo_from_link() {
        let text = "The weights are in [peonist-ai/halogen-qwen3.8-27b-ht4](https://huggingface.co/peonist-ai/halogen-qwen3.8-27b-ht4):";
        assert_eq!(
            find_hf_repo(text),
            Some("peonist-ai/halogen-qwen3.8-27b-ht4".to_string())
        );
    }

    #[test]
    fn test_find_hf_repo_from_download_command() {
        let text = "huggingface-cli download RecursiveSI/flint-v1.1-int4 \\\n  --revision 9f9dcd";
        assert_eq!(
            find_hf_repo(text),
            Some("RecursiveSI/flint-v1.1-int4".to_string())
        );
    }

    #[test]
    fn test_find_hf_repo_skips_the_image_repository() {
        let text = "ghcr.io/peonist-ai/halogen-flash-server:0.21.0-flint-preview";
        assert_eq!(find_hf_repo(text), None);
    }

    #[test]
    fn test_find_checkpoint_from_table() {
        let text = "| `qwen4-35b-a3b-ht4.hgn` | 18.4 GB | the checkpoint, 4 bits a weight |";
        assert_eq!(
            find_checkpoint(text),
            Some("qwen4-35b-a3b-ht4.hgn".to_string())
        );
    }

    #[test]
    fn test_find_checkpoint_from_flag() {
        let text = "-e HALOGEN_CHECKPOINT=/models/qwen38-27b-ht4.hgn \\";
        assert_eq!(
            find_checkpoint(text),
            Some("qwen38-27b-ht4.hgn".to_string())
        );
    }

    #[test]
    fn test_find_context() {
        assert_eq!(
            find_context("a 262,144-token context and four slots"),
            Some(262_144)
        );
        assert_eq!(
            find_context("up to 1,048,576 tokens, and says what it chose"),
            Some(1_048_576)
        );
        assert_eq!(find_context("no context here"), None);
    }

    #[test]
    fn test_find_serve_model() {
        assert_eq!(
            find_serve_model("-e HALOGEN_SERVE_MODEL=flint"),
            Some("flint".to_string())
        );
        assert_eq!(find_serve_model("nothing"), None);
    }

    #[test]
    fn test_find_image_tag() {
        let text = "ghcr.io/peonist-ai/halogen-flash-server:0.20.7-inkling-preview";
        assert_eq!(
            find_image_tag(text),
            Some("0.20.7-inkling-preview".to_string())
        );
    }

    #[test]
    fn test_find_preview_suffix() {
        let text = "ghcr.io/peonist-ai/halogen-flash-server:0.21.0-flint-preview";
        assert_eq!(
            find_preview_suffix(text),
            Some("-flint-preview".to_string())
        );
    }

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

    #[test]
    fn test_embedded_snapshot_reads() {
        let registry = embedded().expect("the embedded snapshot parses");
        assert_eq!(registry.image.repository, IMAGE_REPOSITORY);
    }

    #[test]
    fn test_latest_tag_with_suffix() {
        let registry = embedded().expect("the embedded snapshot parses");
        if let Some(tag) = registry.latest_tag_with_suffix("-flint-preview") {
            assert!(tag.ends_with("-flint-preview"));
        }
    }
}
