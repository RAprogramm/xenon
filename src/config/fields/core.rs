// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Core config fields — checkpoint integrity, engine config, model ID, API key,
//! context, KV, vision, NPU, extra.

use crate::config::{
    Config,
    fields::{bool_text, number_text, set_bool, set_number, set_string, string_text}
};

config_group! {
    CoreFields {
        "CHECKPOINT_SHA256" : string => checkpoint_sha256,
        "VISION_SHA256" : string => vision_sha256,
        "HALOGEN_IMAGE" : string => halogen_image,
        "HALOGEN_MODEL_ID" : string => halogen_model_id,
        "HALOGEN_CHECKPOINT" : string => halogen_checkpoint,
        "HALOGEN_API_KEY" : string => halogen_api_key,
        "HALOGEN_CTX" : u64 => halogen_ctx,
        "HALOGEN_KV_SLOTS" : u32 => halogen_kv_slots,
        "HALOGEN_KV_POOL_POSITIONS" : u64 => halogen_kv_pool_positions,
        "HALOGEN_KV8" : bool => halogen_kv8,
        "HALOGEN_VISION_TOWER" : bool => halogen_vision_tower,
        "HALOGEN_REASONING_EFFORT" : string => halogen_reasoning_effort,
        "HALOGEN_NPU_MODELS" : string => halogen_npu_models,
        "HALOGEN_NPU_DEVICE" : string => halogen_npu_device,
        "HALOGEN_NPU_HOST_FLOOR_GIB" : u64 => halogen_npu_host_floor_gib,
        "HALOGEN_EXTRA_ENV" : string => halogen_extra_env,
        "HALOGEN_INKLING_IMAGE" : string => halogen_inkling_image,
        "HALOGEN_FLINT_IMAGE" : string => halogen_flint_image,
        "HF_TOKEN" : string => hf_token,
    }
}
