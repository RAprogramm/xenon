// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Which checkpoint a deployment runs and what kind it is.

use std::path::PathBuf;

use super::constants::{CHECKPOINT_FILE_LEGACY, CHECKPOINT_FILE_V2};
use crate::{config::Config, registry::models::ModelKey};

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
    Qwen4_35B,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_selected_checkpoint_default() {
        let config = Config::default();
        assert_eq!(selected_checkpoint(&config), CHECKPOINT_FILE_V2);
    }
}
