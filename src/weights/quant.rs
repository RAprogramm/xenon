// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Which weight files a quant needs and which the download skips.

use super::constants::{
    CHECKPOINT_FILE_HT43, CHECKPOINT_FILE_LEGACY, CHECKPOINT_FILE_V2, LEGACY_OVERLAY_FILE,
    MTP_FILE, NGRAM_FILE, SPEED_OVERLAY_FILE, VISION_FILE
};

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
