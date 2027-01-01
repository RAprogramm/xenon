// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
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
//! # Ok(())
//! # }
//! ```

mod cache;
mod catalog;
mod docs;

pub use docs::DOCS_ROOT;
mod engine;
mod image;
mod model;
mod npu;
mod site;

pub use cache::{
    current, current_model, embedded, fresh_cache, load_cache, needs_refresh_at, save_cache
};
pub use catalog::{FIRST_FETCH_WAIT, ensure_fresh, fetch_catalog, refresh, refresh_in_background};
pub use engine::{
    EngineUpdate, EngineVersions, engine_update, engine_versions, engine_versions_from,
    newer_stable_version, notify_due, notify_engine_update_if_new
};
pub use model::{IMAGE_REPOSITORY, UpstreamFile, UpstreamImage, UpstreamModel, UpstreamRegistry};
pub(crate) use npu::link_next_url;
pub use npu::{
    NPU_REPO_PREFIX, UpstreamNpu, account_repos, fetch as fetch_npu, repo_card, repo_gib
};
pub use site::fetch as fetch_site;

use crate::error::{AppError, AppResult};

/// The files a Hugging Face repository lists, with their sizes and hashes.
///
/// # Errors
///
/// Returns an error when the request fails or the repository lists no files.
pub(crate) async fn fetch_hf_files(
    client: &reqwest::Client,
    repo: &str
) -> AppResult<Vec<UpstreamFile>> {
    let url = format!("https://huggingface.co/api/models/{repo}?blobs=true");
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

/// Create the HTTP client used for registry requests.
fn http_client() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .user_agent("xenon-registry/1.0")
        .build()
        .map_err(AppError::from)
}
