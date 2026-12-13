// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Weights management — HF API, download, integrity checks, quant handling.
//! Matches halogen-flash-server's FLAGS.md and checkpoint handling.

pub mod checker;
pub mod downloader;
pub mod hf_api;
pub mod integrity;
pub mod progress;

use std::path::{Path, PathBuf};

pub use checker::{WeightsCheck, weights_check, weights_check_auto, weights_fresh};
pub use downloader::{DownloadResult, download_repo, download_weights};
pub use hf_api::{HfApi, RemoteFileInfo};
pub use integrity::verify_checkpoint;

pub use crate::hash::verify_file_sha256;
use crate::{config::Config, registry::models::ModelKey};

/// Current quant checkpoint file (v2).
pub const CHECKPOINT_FILE_V2: &str = "qwen38-flash-next-v2.hgn";

/// Smaller quant checkpoint file (ht43).
pub const CHECKPOINT_FILE_HT43: &str = "qwen38-flash-next-ht43.hgn";

/// Legacy quant checkpoint file (w4b).
pub const CHECKPOINT_FILE_LEGACY: &str = "qwen38-flash-next-w4b.hgn";

/// Lookup table (ngram) shared by v2 and ht43.
pub const NGRAM_FILE: &str = "qwen38-flash-next-ngram.hgn";

/// Legacy quality overlay (w4b only).
pub const LEGACY_OVERLAY_FILE: &str = "qwen38-flash-next-w4b.overlay.hgn";

/// Speed overlay (w4b only, `HALOGEN_CK_OVERLAY`).
pub const SPEED_OVERLAY_FILE: &str = "qwen38-flash-next-w4b.overlay-speed.hgn";

/// MTP head (GGUF trunk only).
pub const MTP_FILE: &str = "qwen38-flash-next-mtp.hgn";

/// Vision sidecar (shared by all quants).
pub const VISION_FILE: &str = "qwen38-flash-next-vision.hgn";

/// Tokenizer files (not LFS, not in tree API).
pub const TOKENIZER_FILES: &[&str] = &[
    "tokenizer/chat_template.jinja",
    "tokenizer/generation_config.json",
    "tokenizer/merges.txt",
    "tokenizer/tokenizer.json",
    "tokenizer/tokenizer_config.json",
    "tokenizer/vocab.json"
];

/// Required tokenizer files (server won't start without these).
pub const TOKENIZER_REQUIRED: &[&str] = &[
    "tokenizer/tokenizer.json",
    "tokenizer/tokenizer_config.json"
];

/// Minimum image version for v2 support.
pub const V2_MIN_IMAGE: &str = "0.15.0";

/// Minimum image version for ht43 support.
pub const HT43_MIN_IMAGE: &str = "0.16.0";

/// Minimum image version for 8-bit KV cache.
pub const KV8_MIN_IMAGE: &str = "0.18.9";

/// Weights repository ID on Hugging Face.
pub const HF_REPO_ID: &str = "peonist-ai/halogen-qwen3.8-flash-next";
/// The tree API answer that lists the weights files.
pub const HF_TREE_API: &str =
    "https://huggingface.co/api/models/peonist-ai/halogen-qwen3.8-flash-next/tree/main";
/// The base of the direct download links for the weights files.
pub const HF_RESOLVE_URL: &str =
    "https://huggingface.co/peonist-ai/halogen-qwen3.8-flash-next/resolve/main";

/// Get the weights directory for the main model.
#[must_use]
pub fn weights_dir(config: &Config) -> PathBuf {
    crate::registry::model_dir(ModelKey::Qwen, config)
}

/// Checkpoint type detected from file extension/path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckpointType {
    /// Native .hgn checkpoint (v2, ht43, w4b)
    HgNative,
    /// GGUF checkpoint (since 0.7.0)
    Gguf,
    /// Qwen3.8-27B checkpoint (since 0.21.0)
    Qwen27B,
    /// Qwen4-35B-A3B checkpoint (since 0.22.0)
    Qwen4_35B
}

/// Get the checkpoint base name for the current deployment.
#[must_use]
pub fn selected_checkpoint(config: &Config) -> String {
    if let Some(cp) = &config.halogen_checkpoint {
        return std::path::Path::new(cp)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
    }

    let dir = weights_dir(config);
    if dir.join(CHECKPOINT_FILE_LEGACY).exists() && !dir.join(CHECKPOINT_FILE_V2).exists() {
        CHECKPOINT_FILE_LEGACY.to_string()
    } else {
        CHECKPOINT_FILE_V2.to_string()
    }
}

/// How current the files in a folder are, when the listing answers.
///
/// The main model is measured against its own repository and the checkpoint
/// the configuration names. A catalog model is measured against the
/// repository the catalog lists for it: every file the listing publishes has
/// to sit in the folder at the size the listing gives.
///
/// # Arguments
///
/// * `config` — the configuration the flag and the checkpoint come from.
/// * `model` — the model the folder belongs to.
/// * `dir` — the folder that holds the weights.
///
/// # Returns
///
/// `Some("current")`, `Some("changed")`, or `None` when the listing stays
/// silent.
///
/// # Errors
///
/// Returns an error when the check cannot run.
pub fn freshness_for(
    config: &Config,
    model: ModelKey,
    dir: &Path
) -> crate::error::AppResult<Option<String>> {
    if model == ModelKey::Qwen {
        return checker::weights_fresh(
            dir,
            config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false),
            &selected_checkpoint(config)
        );
    }

    let catalog = crate::registry::upstream::current();
    let Some(entry) = catalog.model(model.upstream_key()) else {
        return Ok(None);
    };

    let api = crate::weights::hf_api::HfApi::with_repo(entry.hf_repo.clone());
    let Ok(table) = api.fetch_tree() else {
        return Ok(None);
    };

    let changed = entry.files.iter().any(|file| {
        let local = dir.join(&file.path).metadata().map_or(0, |m| m.len());
        table
            .iter()
            .find(|remote| remote.path == file.path)
            .map_or(local != file.size, |remote| remote.size != local)
    });

    Ok(Some(
        if changed { "changed" } else { "current" }.to_string()
    ))
}

/// Detect the type of checkpoint from the file name/path.
#[must_use]
pub fn detect_checkpoint_type(checkpoint: &str) -> CheckpointType {
    let lower = checkpoint.to_lowercase();
    let is_gguf = lower
        .rsplit_once('.')
        .is_some_and(|(_, extension)| extension == "gguf");
    if is_gguf {
        CheckpointType::Gguf
    } else if lower.contains("qwen38-27b") || lower.contains("27b") {
        CheckpointType::Qwen27B
    } else if lower.contains("qwen4-35b") || lower.contains("35b-a3b") {
        CheckpointType::Qwen4_35B
    } else {
        CheckpointType::HgNative
    }
}

/// Check if the deployment runs the legacy quant (w4b).
#[must_use]
pub fn is_legacy_quant(config: &Config) -> bool {
    selected_checkpoint(config) == CHECKPOINT_FILE_LEGACY
}

/// Check if the deployment runs a GGUF checkpoint.
#[must_use]
pub fn is_gguf_checkpoint(config: &Config) -> bool {
    config
        .halogen_checkpoint
        .as_ref()
        .is_some_and(|cp| detect_checkpoint_type(cp) == CheckpointType::Gguf)
}

/// Get the list of .hgn files needed for the current quant.
#[must_use]
pub fn quant_files(config: &Config) -> Vec<String> {
    quant_files_for_checkpoint(&selected_checkpoint(config))
}

/// Get the list of .hgn files for the OTHER quant (excluded from download).
#[must_use]
pub fn other_quant_files(config: &Config) -> Vec<String> {
    other_quant_files_for_checkpoint(&selected_checkpoint(config))
}

/// The size in gibibytes of a size in bytes.
///
/// # Arguments
///
/// * `bytes` — the size in bytes.
///
/// # Returns
///
/// The size in gibibytes.
#[must_use]
pub fn gibibytes(bytes: u64) -> f64 {
    const BYTES_IN_GIB: f64 = 1_073_741_824.0;
    const TWO_POW_32: f64 = 4_294_967_296.0;

    let high = f64::from(u32::try_from(bytes >> 32).unwrap_or(u32::MAX)) * TWO_POW_32;
    let low = f64::from(u32::try_from(bytes & 0xffff_ffff).unwrap_or(u32::MAX));

    (high + low) / BYTES_IN_GIB
}

/// Size floors for offline validation (in GiB).
///
/// A file with no floor is accepted at any size when the remote table is
/// missing, so every file the checker walks carries one.
#[must_use]
pub fn quant_floor_gib(file: &str) -> u64 {
    match file {
        CHECKPOINT_FILE_LEGACY => 110,
        CHECKPOINT_FILE_V2 => 55,
        CHECKPOINT_FILE_HT43 => 50,
        NGRAM_FILE => 42,
        LEGACY_OVERLAY_FILE => 2,
        VISION_FILE => 1,
        _ => 0
    }
}

/// Expected download size for a fresh volume (in GiB).
#[must_use]
pub fn quant_download_gib(checkpoint: &str) -> u64 {
    match checkpoint {
        CHECKPOINT_FILE_LEGACY => 118,
        CHECKPOINT_FILE_HT43 => 102,
        _ => 110
    }
}

/// Expected file sizes for offline estimation (in GiB).
#[must_use]
pub fn quant_expected_gib(file: &str) -> u64 {
    match file {
        CHECKPOINT_FILE_LEGACY => 110,
        CHECKPOINT_FILE_V2 => 62,
        CHECKPOINT_FILE_HT43 => 54,
        NGRAM_FILE => 48,
        LEGACY_OVERLAY_FILE => 3,
        VISION_FILE => 1,
        _ => 0
    }
}

/// Calculate remaining download size in GiB.
#[must_use]
pub fn weights_remaining_gib(
    dir: &Path,
    vision: bool,
    checkpoint: &str,
    remote_table: Option<&Vec<RemoteFileInfo>>
) -> u64 {
    let mut remaining = 0u64;
    let files = quant_files_for_checkpoint(checkpoint);

    for file in files {
        remaining += missing_bytes(dir, &file, expected_size(remote_table, &file));
    }

    if vision {
        remaining += missing_bytes(dir, VISION_FILE, expected_size(remote_table, VISION_FILE));
    }

    remaining.div_ceil(1024 * 1024 * 1024)
}

/// Expected byte size of a weights file, taken from the remote listing when
/// available.
fn expected_size(remote_table: Option<&Vec<RemoteFileInfo>>, file: &str) -> u64 {
    let local_estimate = quant_expected_gib(file) * 1024 * 1024 * 1024;
    remote_table.map_or(local_estimate, |table| {
        table
            .iter()
            .find(|f| f.path == file)
            .map_or(local_estimate, |f| f.size)
    })
}

/// Number of bytes still missing for a weights file on disk.
fn missing_bytes(dir: &Path, file: &str, expected: u64) -> u64 {
    match dir.join(file).metadata() {
        Ok(meta) if meta.len() < expected => expected - meta.len(),
        Ok(_) => 0,
        Err(_) => expected
    }
}

/// Get quant files for a specific checkpoint.
fn quant_files_for_checkpoint(checkpoint: &str) -> Vec<String> {
    if checkpoint == CHECKPOINT_FILE_LEGACY {
        vec![
            CHECKPOINT_FILE_LEGACY.to_string(),
            LEGACY_OVERLAY_FILE.to_string(),
        ]
    } else if checkpoint == CHECKPOINT_FILE_HT43 {
        vec![CHECKPOINT_FILE_HT43.to_string(), NGRAM_FILE.to_string()]
    } else {
        vec![CHECKPOINT_FILE_V2.to_string(), NGRAM_FILE.to_string()]
    }
}

/// Download exclusion list for hf download command.
///
/// The speed overlay and the MTP head are part of the release, not of the
/// model files the server reads.
#[must_use]
pub fn hf_download_excludes(vision: bool, checkpoint: &str) -> Vec<String> {
    let mut excludes = vec![SPEED_OVERLAY_FILE.to_string(), MTP_FILE.to_string()];
    excludes.extend(other_quant_files_for_checkpoint(checkpoint));
    if !vision {
        excludes.push(VISION_FILE.to_string());
    }
    excludes
}

fn other_quant_files_for_checkpoint(checkpoint: &str) -> Vec<String> {
    if checkpoint == CHECKPOINT_FILE_LEGACY {
        vec![
            CHECKPOINT_FILE_V2.to_string(),
            CHECKPOINT_FILE_HT43.to_string(),
            NGRAM_FILE.to_string(),
        ]
    } else if checkpoint == CHECKPOINT_FILE_HT43 {
        vec![
            CHECKPOINT_FILE_LEGACY.to_string(),
            LEGACY_OVERLAY_FILE.to_string(),
            CHECKPOINT_FILE_V2.to_string(),
        ]
    } else {
        vec![
            CHECKPOINT_FILE_HT43.to_string(),
            CHECKPOINT_FILE_LEGACY.to_string(),
            LEGACY_OVERLAY_FILE.to_string(),
        ]
    }
}

/// Check if v2 is properly installed (not truncated).
#[must_use]
pub fn v2_installed(dir: &Path) -> bool {
    let file = dir.join(CHECKPOINT_FILE_V2);
    if !file.exists() {
        return false;
    }
    let Ok(meta) = std::fs::metadata(&file) else {
        return false;
    };
    meta.len() >= quant_floor_gib(CHECKPOINT_FILE_V2) * 1024 * 1024 * 1024
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn test_gibibytes_covers_large_and_empty_sizes() {
        let gib = 1024_u64.pow(3);

        assert!((gibibytes(0) - 0.0).abs() < f64::EPSILON);
        assert!((gibibytes(48 * gib) - 48.0).abs() < f64::EPSILON);
        assert!((gibibytes(62 * gib + gib / 2) - 62.5).abs() < f64::EPSILON);
    }

    #[test]
    fn every_checked_file_carries_a_floor() {
        let gib = 1024_u64.pow(3);

        assert_eq!(quant_floor_gib(CHECKPOINT_FILE_V2) * gib, 55 * gib);
        assert_eq!(quant_floor_gib(VISION_FILE) * gib, gib);
    }

    #[test]
    fn test_selected_checkpoint_default() {
        let config = Config::default();
        assert_eq!(selected_checkpoint(&config), CHECKPOINT_FILE_V2);
    }

    #[test]
    fn test_quant_files_v2() {
        let config = Config {
            halogen_checkpoint: Some("/models/qwen38-flash-next-v2.hgn".to_string()),
            ..Config::default()
        };
        let files = quant_files(&config);
        assert!(files.iter().any(|i| i == CHECKPOINT_FILE_V2));
        assert!(files.iter().any(|i| i == NGRAM_FILE));
    }

    #[test]
    fn test_quant_files_ht43() {
        let config = Config {
            halogen_checkpoint: Some("/models/qwen38-flash-next-ht43.hgn".to_string()),
            ..Config::default()
        };
        let files = quant_files(&config);
        assert!(files.iter().any(|i| i == CHECKPOINT_FILE_HT43));
        assert!(files.iter().any(|i| i == NGRAM_FILE));
    }

    #[test]
    fn test_quant_files_legacy() {
        let config = Config {
            halogen_checkpoint: Some("/models/qwen38-flash-next-w4b.hgn".to_string()),
            ..Config::default()
        };
        let files = quant_files(&config);
        assert!(files.iter().any(|i| i == CHECKPOINT_FILE_LEGACY));
        assert!(
            files
                .iter()
                .any(|i| i == "qwen38-flash-next-w4b.overlay.hgn")
        );
    }

    #[test]
    fn test_hf_download_excludes() {
        let excludes = hf_download_excludes(false, CHECKPOINT_FILE_V2);
        assert!(excludes.iter().any(|i| i == VISION_FILE));
        assert!(
            excludes
                .iter()
                .any(|i| i == "qwen38-flash-next-w4b.overlay-speed.hgn")
        );
        assert!(excludes.iter().any(|i| i == "qwen38-flash-next-mtp.hgn"));
    }
}
