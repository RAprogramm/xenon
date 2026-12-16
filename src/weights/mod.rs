// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Weights management — HF API, download, integrity checks, quant handling.
//! Matches halogen-flash-server's FLAGS.md and checkpoint handling.
//!
//! The layer splits by job: the constants module names the files and
//! endpoints, the checkpoint module picks the checkpoint a deployment runs,
//! the quant module decides which files a quant needs, the sizes module
//! does the size maths, and the freshness module compares a folder against
//! the listing it should match. The checking and downloading halves live in
//! [`checker`] and [`downloader`].

pub mod checker;
pub mod downloader;
pub mod hf_api;
pub mod integrity;
pub mod progress;

mod checkpoint;
mod constants;
mod freshness;
mod quant;
mod sizes;

pub use checker::{WeightsCheck, weights_check, weights_check_auto, weights_fresh};
pub use checkpoint::{
    CheckpointType, detect_checkpoint_type, is_gguf_checkpoint, is_legacy_quant,
    selected_checkpoint, weights_dir,
};
pub use constants::{
    CHECKPOINT_FILE_HT43, CHECKPOINT_FILE_LEGACY, CHECKPOINT_FILE_V2, HF_REPO_ID, HF_RESOLVE_URL,
    HF_TREE_API, HT43_MIN_IMAGE, KV8_MIN_IMAGE, LEGACY_OVERLAY_FILE, MTP_FILE, NGRAM_FILE,
    SPEED_OVERLAY_FILE, TOKENIZER_FILES, TOKENIZER_REQUIRED, V2_MIN_IMAGE, VISION_FILE,
};
pub use downloader::{DownloadResult, download_repo, download_weights};
pub use freshness::freshness_for;
pub use hf_api::{HfApi, RemoteFileInfo};
pub use integrity::verify_checkpoint;
pub(crate) use quant::quant_files_for_checkpoint;
pub use quant::{hf_download_excludes, other_quant_files, quant_files};
pub use sizes::{
    gibibytes, quant_download_gib, quant_expected_gib, quant_floor_gib, v2_installed,
    weights_remaining_gib,
};

pub use crate::hash::verify_file_sha256;
