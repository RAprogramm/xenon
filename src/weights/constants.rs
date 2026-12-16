// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The file names, versions, and endpoints the weights layer works with.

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
    "tokenizer/vocab.json",
];

/// Required tokenizer files (server won't start without these).
pub const TOKENIZER_REQUIRED: &[&str] = &[
    "tokenizer/tokenizer.json",
    "tokenizer/tokenizer_config.json",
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
