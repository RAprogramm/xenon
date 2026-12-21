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

mod cache;
mod catalog;
mod docs;

pub use docs::DOCS_ROOT;
mod engine;
mod image;
mod model;
mod npu;
mod site;

pub use cache::{current, current_model, embedded, fresh_cache, load_cache, now_secs, save_cache};
pub use catalog::{ensure_fresh, fetch_catalog, refresh, refresh_in_background};
pub use engine::{EngineUpdate, engine_update, notify_due, notify_engine_update_if_new};
pub use model::{IMAGE_REPOSITORY, UpstreamFile, UpstreamImage, UpstreamModel, UpstreamRegistry};
pub use npu::{
    NPU_REPO_PREFIX, UpstreamNpu, account_repos, fetch as fetch_npu, repo_card, repo_gib
};
pub use site::fetch as fetch_site;

use crate::error::{AppError, AppResult};

/// Create the HTTP client used for registry requests.
fn http_client() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .user_agent("xenon-registry/1.0")
        .build()
        .map_err(AppError::from)
}
