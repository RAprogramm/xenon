// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The sections a preset carries: the model settings and the NPU ones.

use serde::{Deserialize, Serialize};

/// The big model and its memory shape.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSection {
    /// The registry key of the model, for example `qwen4-35b`.
    #[serde(default)]
    pub key:              String,
    /// A checkpoint path that overrides the registry default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint:       Option<String>,
    /// The context one request may use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ctx:              Option<u64>,
    /// The positions resident across all conversations; the memory knob.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kv_pool:          Option<u64>,
    /// The conversations generating at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kv_slots:         Option<u32>,
    /// The widest single prefill call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tok:          Option<u32>,
    /// The 8-bit KV cache; the answers can differ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kv8:              Option<bool>,
    /// The static `YaRN` factor for contexts past the native `262,144` on
    /// Flash-Next and 27B.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rope_yarn:        Option<u32>,
    /// The sparse-attention budget; the answers on long prompts can differ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indexer_budget:   Option<u32>,
    /// Whether the vision tower is served.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vision:           Option<bool>,
    /// The reasoning effort for a request that names none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>
}

/// The small models served beside the big one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpuSection {
    /// The NPU model names, as the server's `HALOGEN_NPU_MODELS` takes them.
    #[serde(default)]
    pub models: Vec<String>
}
