// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Core config fields — checkpoint integrity, engine config, model ID, API key,
//! context, KV, vision, NPU, extra.

use crate::{
    config::{
        Config,
        fields::{get_bool, get_number, get_string, set_bool, set_number, set_string}
    },
    error::AppResult
};

pub struct CoreFields;

impl CoreFields {
    /// The keys this group handles.
    #[must_use]
    #[allow(clippy::missing_const_for_fn)]
    pub fn keys() -> &'static [&'static str] {
        &[
            "CHECKPOINT_SHA256",
            "VISION_SHA256",
            "HALOGEN_IMAGE",
            "HALOGEN_MODEL_ID",
            "HALOGEN_CHECKPOINT",
            "HALOGEN_API_KEY",
            "HALOGEN_CTX",
            "HALOGEN_KV_SLOTS",
            "HALOGEN_KV_POOL_POSITIONS",
            "HALOGEN_KV8",
            "HALOGEN_VISION_TOWER",
            "HALOGEN_REASONING_EFFORT",
            "HALOGEN_NPU_MODELS",
            "HALOGEN_NPU_DEVICE",
            "HALOGEN_NPU_HOST_FLOOR_GIB",
            "HALOGEN_EXTRA_ENV",
            "HALOGEN_INKLING_IMAGE",
            "HALOGEN_FLINT_IMAGE",
            "HALOGEN_QWEN_HF_URL",
            "HF_TOKEN"
        ]
    }

    /// Set a field in this group.
    ///
    /// # Errors
    ///
    /// Returns an error when the value does not fit the key.
    pub fn set(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
        match key {
            "CHECKPOINT_SHA256" => Ok(set_string(&mut config.checkpoint_sha256, value)),
            "VISION_SHA256" => Ok(set_string(&mut config.vision_sha256, value)),
            "HALOGEN_IMAGE" => Ok(set_string(&mut config.halogen_image, value)),
            "HALOGEN_MODEL_ID" => Ok(set_string(&mut config.halogen_model_id, value)),
            "HALOGEN_CHECKPOINT" => Ok(set_string(&mut config.halogen_checkpoint, value)),
            "HALOGEN_API_KEY" => Ok(set_string(&mut config.halogen_api_key, value)),
            "HALOGEN_CTX" => {
                set_number(&mut config.halogen_ctx, path, value, "HALOGEN_CTX", "u64")
            }
            "HALOGEN_KV_SLOTS" => set_number(
                &mut config.halogen_kv_slots,
                path,
                value,
                "HALOGEN_KV_SLOTS",
                "u32"
            ),
            "HALOGEN_KV_POOL_POSITIONS" => set_number(
                &mut config.halogen_kv_pool_positions,
                path,
                value,
                "HALOGEN_KV_POOL_POSITIONS",
                "u64"
            ),
            "HALOGEN_KV8" => Ok(set_bool(&mut config.halogen_kv8, value)),
            "HALOGEN_VISION_TOWER" => Ok(set_bool(&mut config.halogen_vision_tower, value)),
            "HALOGEN_REASONING_EFFORT" => {
                Ok(set_string(&mut config.halogen_reasoning_effort, value))
            }
            "HALOGEN_NPU_MODELS" => Ok(set_string(&mut config.halogen_npu_models, value)),
            "HALOGEN_NPU_DEVICE" => Ok(set_string(&mut config.halogen_npu_device, value)),
            "HALOGEN_NPU_HOST_FLOOR_GIB" => set_number(
                &mut config.halogen_npu_host_floor_gib,
                path,
                value,
                "HALOGEN_NPU_HOST_FLOOR_GIB",
                "u64"
            ),
            "HALOGEN_EXTRA_ENV" => Ok(set_string(&mut config.halogen_extra_env, value)),
            "HALOGEN_INKLING_IMAGE" => Ok(set_string(&mut config.halogen_inkling_image, value)),
            "HALOGEN_FLINT_IMAGE" => Ok(set_string(&mut config.halogen_flint_image, value)),
            "HALOGEN_QWEN_HF_URL" => Ok(set_string(&mut config.halogen_qwen_hf_url, value)),
            "HF_TOKEN" => Ok(set_string(&mut config.hf_token, value)),
            _ => Ok(false)
        }
    }

    /// Get a field from this group.
    #[must_use]
    pub fn get(config: &Config, key: &str) -> Option<String> {
        match key {
            "CHECKPOINT_SHA256" => get_string(&config.checkpoint_sha256),
            "VISION_SHA256" => get_string(&config.vision_sha256),
            "HALOGEN_IMAGE" => get_string(&config.halogen_image),
            "HALOGEN_MODEL_ID" => get_string(&config.halogen_model_id),
            "HALOGEN_CHECKPOINT" => get_string(&config.halogen_checkpoint),
            "HALOGEN_API_KEY" => get_string(&config.halogen_api_key),
            "HALOGEN_CTX" => get_number(&config.halogen_ctx),
            "HALOGEN_KV_SLOTS" => get_number(&config.halogen_kv_slots),
            "HALOGEN_KV_POOL_POSITIONS" => get_number(&config.halogen_kv_pool_positions),
            "HALOGEN_KV8" => get_bool(&config.halogen_kv8),
            "HALOGEN_VISION_TOWER" => get_bool(&config.halogen_vision_tower),
            "HALOGEN_REASONING_EFFORT" => get_string(&config.halogen_reasoning_effort),
            "HALOGEN_NPU_MODELS" => get_string(&config.halogen_npu_models),
            "HALOGEN_NPU_DEVICE" => get_string(&config.halogen_npu_device),
            "HALOGEN_NPU_HOST_FLOOR_GIB" => get_number(&config.halogen_npu_host_floor_gib),
            "HALOGEN_EXTRA_ENV" => get_string(&config.halogen_extra_env),
            "HALOGEN_INKLING_IMAGE" => get_string(&config.halogen_inkling_image),
            "HALOGEN_FLINT_IMAGE" => get_string(&config.halogen_flint_image),
            "HALOGEN_QWEN_HF_URL" => get_string(&config.halogen_qwen_hf_url),
            "HF_TOKEN" => get_string(&config.hf_token),
            _ => None
        }
    }
}
