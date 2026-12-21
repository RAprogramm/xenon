// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Reading the model catalog at runtime: the weights repositories and the
//! documentation pages.

use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration
};

use super::{
    cache::{fresh_cache, has_cache, load_cache, needs_refresh, save_cache, store},
    docs::{
        DOCS_ROOT, MODEL_PAGES, find_checkpoint, find_context, find_hf_repo, find_image_tag,
        find_preview_suffix, find_serve_model
    },
    engine::notify_engine_update_if_new,
    http_client,
    image::fetch_image_tags,
    model::{
        IMAGE_REPOSITORY, UpstreamFile, UpstreamImage, UpstreamModel, UpstreamRegistry, newest_tag
    }
};
use crate::{
    cli::output::warn,
    error::{AppError, AppResult},
    time::now_secs
};

/// Root of the Hugging Face model API.
const HF_API: &str = "https://huggingface.co/api/models";

/// How long a command without a cache holds for the first fetch.
const FIRST_FETCH_WAIT: Duration = Duration::from_secs(5);

/// Whether a background refresh runs in this process.
static REFRESH_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// Fill the NPU catalog of an answer that predates it, and re-store.
///
/// A cache written before the NPU catalog existed is otherwise fresh for a
/// day with an empty list; one full fetch closes the gap.
async fn refresh_npu(mut cached: UpstreamRegistry) -> AppResult<UpstreamRegistry> {
    let client = http_client()?;
    if let Ok(list) = super::npu::fetch(&client).await
        && !list.is_empty()
    {
        cached.npu = list;
        let _ = save_cache(&cached);
    }
    store(cached.clone());
    Ok(cached)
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
        if cached.npu.is_empty() {
            return refresh_npu(cached).await;
        }
        store(cached.clone());
        return Ok(cached);
    }
    let client = http_client()?;
    let tags = fetch_image_tags(&client).await?;
    let npu_client = client.clone();
    let npu_handle = tokio::spawn(async move { super::npu::fetch(&npu_client).await });
    let mut set = tokio::task::JoinSet::new();
    for (index, (key, label, page)) in MODEL_PAGES.iter().enumerate() {
        let client = client.clone();
        let key = (*key).to_string();
        let label = (*label).to_string();
        let page = (*page).to_string();
        let tags = tags.clone();
        set.spawn(async move {
            let outcome = fetch_model(&client, &key, &label, &page, &tags).await;
            (index, key, outcome)
        });
    }
    let mut outcomes = Vec::with_capacity(MODEL_PAGES.len());
    while let Some(joined) = set.join_next().await {
        outcomes.push(joined.map_err(|error| AppError::NetworkError {
            message: format!("the catalog fetch failed: {error}")
        })?);
    }
    outcomes.sort_by_key(|(index, _, _)| *index);
    let mut models = BTreeMap::new();
    let mut incomplete = false;
    for (_, key, outcome) in outcomes {
        match outcome {
            Ok(model) => {
                models.insert(key, model);
            }
            Err(error) => {
                incomplete = true;
                warn(&format!(
                    "The catalog has no entry for {key} right now: {error}"
                ));
            }
        }
    }
    let previous = load_cache();
    let failed_and_uncached = incomplete && previous.is_none();
    if incomplete && let Some(cached) = &previous {
        for (key, model) in &cached.models {
            models.entry(key.clone()).or_insert_with(|| model.clone());
        }
    }
    let fetched_at = if incomplete {
        previous.as_ref().map_or(0, |cached| cached.fetched_at)
    } else {
        now_secs()
    };
    let fetched = npu_handle
        .await
        .ok()
        .and_then(std::result::Result::ok)
        .filter(|list| !list.is_empty());
    let npu = fetched.unwrap_or_else(|| {
        previous
            .as_ref()
            .map_or_else(Vec::new, |cached| cached.npu.clone())
    });
    let registry = UpstreamRegistry {
        fetched_at,
        image: UpstreamImage {
            repository: IMAGE_REPOSITORY.to_string(),
            tags
        },
        models,
        npu
    };
    if !failed_and_uncached {
        let _ = save_cache(&registry);
    }
    store(registry.clone());
    Ok(registry)
}

/// Reset the in-flight flag however the refresh task ends.
struct InFlightGuard;

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        REFRESH_IN_FLIGHT.store(false, Ordering::SeqCst);
    }
}

/// Start a background refresh when the cached answer is stale.
///
/// One refresh runs at a time per process. The task reports nothing: a
/// failure keeps the previous answer, which is what an offline machine and a
/// short command both expect, and the next command reads what it wrote.
pub fn refresh_in_background() {
    if !needs_refresh() {
        return;
    }
    if REFRESH_IN_FLIGHT
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    tokio::spawn(async move {
        let _guard = InFlightGuard;
        if refresh().await.is_ok() {
            notify_engine_update_if_new();
        }
    });
}

/// Make the answer fresh before the command reads it.
///
/// A cache inside the fresh window answers at once. A stale cache refreshes
/// in the background, so the command never waits. A command without any cache
/// holds for at most [`FIRST_FETCH_WAIT`] while the first fetch runs, then
/// falls back to the background refresh — the command answers from the
/// snapshot this once, and the next one reads the fetched answer.
///
/// # Arguments
///
/// * `wait_for_first` — hold briefly for the first fetch when no cache file
///   exists yet; only a command that runs the first-time setup wants this.
pub async fn ensure_fresh(wait_for_first: bool) {
    if !needs_refresh() {
        return;
    }
    if !wait_for_first || has_cache() {
        refresh_in_background();
        return;
    }
    if tokio::time::timeout(FIRST_FETCH_WAIT, refresh())
        .await
        .is_err()
    {
        refresh_in_background();
    }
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
