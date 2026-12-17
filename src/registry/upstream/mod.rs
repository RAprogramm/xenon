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
mod docs;
mod engine;
mod fetch;
mod model;

pub use cache::{
    cache_exists, cache_is_fresh, current, current_model, embedded, fresh_cache, load_cache,
    save_cache
};
pub use engine::{EngineUpdate, engine_update};
pub use fetch::{fetch_catalog, refresh, resolve_image_version};
pub use model::{IMAGE_REPOSITORY, UpstreamFile, UpstreamImage, UpstreamModel, UpstreamRegistry};
