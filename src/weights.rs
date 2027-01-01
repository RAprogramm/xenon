// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Weights management — HF API, download, integrity checks, quant handling.
//! Matches halogen-flash-server's FLAGS.md and checkpoint handling.
//!
//! The layer splits by job: the constants module names the files and
//! endpoints, the checkpoint module picks the checkpoint a deployment runs,
//! the loom module reads the checkpoint that is a Loom program package,
//! the quant module decides which files a quant needs, the sizes module
//! does the size maths, and the freshness module compares a folder against
//! the listing it should match, reads the update date the upstream
//! publishes for a model, and reads the date the folder's own files carry.
//! The checking and downloading halves live in [`checker`] and
//! [`downloader`].

pub mod author;
pub mod checker;
pub mod downloader;
pub mod hf_api;
pub mod progress;

mod checkpoint;
mod constants;
mod facts;
mod freshness;
mod loom;
mod quant;
mod sizes;
mod space;

pub use checker::{WeightsCheck, weights_check, weights_check_auto, weights_fresh};
pub use checkpoint::selected_checkpoint;
pub use constants::{
    CHECKPOINT_FILE_HT43, CHECKPOINT_FILE_LEGACY, CHECKPOINT_FILE_V2, HF_REPO_ID, HF_RESOLVE_URL,
    HF_TREE_API, LEGACY_OVERLAY_FILE, MTP_FILE, NGRAM_FILE, SPEED_OVERLAY_FILE, TOKENIZER_FILES,
    TOKENIZER_REQUIRED, VISION_FILE
};
pub use downloader::{DownloadResult, download_repo, download_weights, report_download};
pub use facts::{Facts, Sampling};
pub use freshness::{
    LocalRevision, added_sizes_agree, folder_date, freshness_for, local_dir_sha, refs_main_sha,
    remote_info_for, revision_date_for, sizes_agree
};
pub use hf_api::{HfApi, RemoteFileInfo, RemoteInfo, resolve_url};
pub use loom::{
    PACKAGE_MOUNT, PackageKind, RefusedField, configured_model_id, loom_package_dir,
    loom_package_id, loom_package_kind, loom_package_name, package_refusals,
    refuse_embedding_package, refuse_package_without_id
};
pub use quant::hf_download_excludes;
pub(crate) use quant::quant_files_for_checkpoint;
pub use sizes::{gibibytes_f64, quant_download_gib, quant_floor_gib, weights_remaining_gib};
