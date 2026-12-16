// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Which weight files a quant needs and which the download skips.

use super::{
    checkpoint::selected_checkpoint,
    constants::{
        CHECKPOINT_FILE_HT43, CHECKPOINT_FILE_LEGACY, CHECKPOINT_FILE_V2, LEGACY_OVERLAY_FILE,
        MTP_FILE, NGRAM_FILE, SPEED_OVERLAY_FILE, VISION_FILE,
    },
};
use crate::config::Config;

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

/// Get quant files for a specific checkpoint.
pub fn quant_files_for_checkpoint(checkpoint: &str) -> Vec<String> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
