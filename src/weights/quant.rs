// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Quant generation definitions and file lists.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Quant generation enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quant {
    /// v2 — current quant (62 GiB + 48 GiB ngram = ~110 GiB)
    V2,
    /// ht43 — smaller quant (54 GiB + 48 GiB ngram = ~102 GiB), always pairs
    /// with 8-bit KV
    HT43,
    /// Legacy w4b — deprecated since engine 0.16.2 (110 GiB + 3 GiB overlay =
    /// ~113 GiB)
    LegacyW4B
}

impl Quant {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::V2 => "v2",
            Self::HT43 => "ht43",
            Self::LegacyW4B => "w4b"
        }
    }

    #[must_use]
    pub const fn checkpoint_file(&self) -> &'static str {
        match self {
            Self::V2 => CHECKPOINT_FILE_V2,
            Self::HT43 => CHECKPOINT_FILE_HT43,
            Self::LegacyW4B => CHECKPOINT_FILE_LEGACY
        }
    }

    #[must_use]
    pub const fn needs_ngram(&self) -> bool {
        matches!(self, Self::V2 | Self::HT43)
    }

    #[must_use]
    pub const fn needs_overlay(&self) -> bool {
        matches!(self, Self::LegacyW4B)
    }

    #[must_use]
    pub const fn pairs_with_kv8(&self) -> bool {
        matches!(self, Self::HT43)
    }

    #[must_use]
    pub const fn download_size_gib(&self) -> u64 {
        match self {
            Self::V2 => 110,
            Self::HT43 => 102,
            Self::LegacyW4B => 118
        }
    }

    #[must_use]
    pub fn from_checkpoint_file(file: &str) -> Option<Self> {
        match file {
            CHECKPOINT_FILE_V2 => Some(Self::V2),
            CHECKPOINT_FILE_HT43 => Some(Self::HT43),
            CHECKPOINT_FILE_LEGACY => Some(Self::LegacyW4B),
            _ => None
        }
    }
}

impl fmt::Display for Quant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// File lists for each quant.
pub struct QuantFiles;

impl QuantFiles {
    /// Files needed for a quant (checkpoint + ngram/overlay).
    #[must_use]
    pub fn for_quant(quant: Quant) -> Vec<&'static str> {
        match quant {
            Quant::V2 => vec![CHECKPOINT_FILE_V2, NGRAM_FILE],
            Quant::HT43 => vec![CHECKPOINT_FILE_HT43, NGRAM_FILE],
            Quant::LegacyW4B => vec![CHECKPOINT_FILE_LEGACY, LEGACY_OVERLAY_FILE]
        }
    }

    /// Files belonging to other quants (excluded from download).
    #[must_use]
    pub fn other_quants(quant: Quant) -> Vec<&'static str> {
        match quant {
            Quant::V2 => vec![
                CHECKPOINT_FILE_HT43,
                CHECKPOINT_FILE_LEGACY,
                LEGACY_OVERLAY_FILE,
            ],
            Quant::HT43 => vec![
                CHECKPOINT_FILE_V2,
                CHECKPOINT_FILE_LEGACY,
                LEGACY_OVERLAY_FILE,
            ],
            Quant::LegacyW4B => vec![CHECKPOINT_FILE_V2, CHECKPOINT_FILE_HT43, NGRAM_FILE]
        }
    }

    /// All known .hgn files in the repo.
    #[must_use]
    pub fn all_hgn_files() -> Vec<&'static str> {
        vec![
            CHECKPOINT_FILE_V2,
            CHECKPOINT_FILE_HT43,
            CHECKPOINT_FILE_LEGACY,
            NGRAM_FILE,
            LEGACY_OVERLAY_FILE,
            SPEED_OVERLAY_FILE,
            MTP_FILE,
        ]
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_quant_from_checkpoint() {
        assert_eq!(
            Quant::from_checkpoint_file(CHECKPOINT_FILE_V2),
            Some(Quant::V2)
        );
        assert_eq!(
            Quant::from_checkpoint_file(CHECKPOINT_FILE_HT43),
            Some(Quant::HT43)
        );
        assert_eq!(
            Quant::from_checkpoint_file(CHECKPOINT_FILE_LEGACY),
            Some(Quant::LegacyW4B)
        );
        assert_eq!(Quant::from_checkpoint_file("unknown.hgn"), None);
    }

    #[test]
    fn test_quant_files() {
        assert_eq!(
            QuantFiles::for_quant(Quant::V2),
            vec![CHECKPOINT_FILE_V2, NGRAM_FILE]
        );
        assert_eq!(
            QuantFiles::for_quant(Quant::HT43),
            vec![CHECKPOINT_FILE_HT43, NGRAM_FILE]
        );
        assert_eq!(
            QuantFiles::for_quant(Quant::LegacyW4B),
            vec![CHECKPOINT_FILE_LEGACY, LEGACY_OVERLAY_FILE]
        );
    }

    #[test]
    fn test_other_quants() {
        let v2_others = QuantFiles::other_quants(Quant::V2);
        assert!(v2_others.contains(&CHECKPOINT_FILE_HT43));
        assert!(v2_others.contains(&CHECKPOINT_FILE_LEGACY));
        assert!(v2_others.contains(&LEGACY_OVERLAY_FILE));

        let legacy_others = QuantFiles::other_quants(Quant::LegacyW4B);
        assert!(legacy_others.contains(&CHECKPOINT_FILE_V2));
        assert!(legacy_others.contains(&NGRAM_FILE));
    }

    #[test]
    fn test_quant_properties() {
        assert!(Quant::V2.needs_ngram());
        assert!(!Quant::V2.needs_overlay());
        assert!(!Quant::V2.pairs_with_kv8());

        assert!(Quant::HT43.needs_ngram());
        assert!(!Quant::HT43.needs_overlay());
        assert!(Quant::HT43.pairs_with_kv8());

        assert!(!Quant::LegacyW4B.needs_ngram());
        assert!(Quant::LegacyW4B.needs_overlay());
        assert!(!Quant::LegacyW4B.pairs_with_kv8());
    }
}
