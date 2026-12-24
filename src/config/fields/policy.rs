// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Policy config fields — max tokens, keepalive, retry, queue, temperature,
//! top-p/k, penalties, schema, tool defer.

use crate::{
    config::{
        Config,
        fields::{bool_text, number_text, set_bool, set_number}
    },
    error::AppResult
};

pub struct PolicyFields;

impl PolicyFields {
    /// The keys this group handles.
    #[must_use]
    pub const fn keys() -> &'static [&'static str] {
        &[
            "HALOGEN_MAX_TOKENS_CAP",
            "HALOGEN_KEEPALIVE_TIMEOUT",
            "HALOGEN_SSE_KEEPALIVE_S",
            "HALOGEN_RETRY_GRACE_S",
            "HALOGEN_QUEUE_TIMEOUT",
            "HALOGEN_MAX_TOKENS_DEFAULT",
            "HALOGEN_TEMPERATURE",
            "HALOGEN_TOP_P",
            "HALOGEN_TOP_K",
            "HALOGEN_MIN_P",
            "HALOGEN_PRESENCE_PENALTY",
            "HALOGEN_FREQUENCY_PENALTY",
            "HALOGEN_REPETITION_PENALTY",
            "HALOGEN_SCHEMA_LENIENT",
            "HALOGEN_SCHEMA_INT_BOUNDS",
            "HALOGEN_TOOL_DEFER"
        ]
    }

    /// Set a field in this group.
    ///
    /// # Errors
    ///
    /// Returns an error when the value does not fit the key.
    pub fn set(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
        if let Some(result) = Self::set_response_policy(config, key, value, path) {
            return result;
        }
        match key {
            "HALOGEN_MAX_TOKENS_CAP" => set_number(
                &mut config.halogen_max_tokens_cap,
                path,
                value,
                "HALOGEN_MAX_TOKENS_CAP",
                "u32"
            ),
            "HALOGEN_KEEPALIVE_TIMEOUT" => set_number(
                &mut config.halogen_keepalive_timeout,
                path,
                value,
                "HALOGEN_KEEPALIVE_TIMEOUT",
                "u64"
            ),
            "HALOGEN_SSE_KEEPALIVE_S" => set_number(
                &mut config.halogen_sse_keepalive_s,
                path,
                value,
                "HALOGEN_SSE_KEEPALIVE_S",
                "u64"
            ),
            "HALOGEN_RETRY_GRACE_S" => set_number(
                &mut config.halogen_retry_grace_s,
                path,
                value,
                "HALOGEN_RETRY_GRACE_S",
                "u64"
            ),
            "HALOGEN_QUEUE_TIMEOUT" => set_number(
                &mut config.halogen_queue_timeout,
                path,
                value,
                "HALOGEN_QUEUE_TIMEOUT",
                "u64"
            ),
            "HALOGEN_MAX_TOKENS_DEFAULT" => set_number(
                &mut config.halogen_max_tokens_default,
                path,
                value,
                "HALOGEN_MAX_TOKENS_DEFAULT",
                "u32"
            ),
            "HALOGEN_TEMPERATURE" => set_number(
                &mut config.halogen_temperature,
                path,
                value,
                "HALOGEN_TEMPERATURE",
                "number"
            ),
            "HALOGEN_TOP_P" => set_number(
                &mut config.halogen_top_p,
                path,
                value,
                "HALOGEN_TOP_P",
                "number"
            ),
            "HALOGEN_TOP_K" => set_number(
                &mut config.halogen_top_k,
                path,
                value,
                "HALOGEN_TOP_K",
                "u32"
            ),
            "HALOGEN_MIN_P" => set_number(
                &mut config.halogen_min_p,
                path,
                value,
                "HALOGEN_MIN_P",
                "number"
            ),
            "HALOGEN_PRESENCE_PENALTY" => set_number(
                &mut config.halogen_presence_penalty,
                path,
                value,
                "HALOGEN_PRESENCE_PENALTY",
                "number"
            ),
            "HALOGEN_FREQUENCY_PENALTY" => set_number(
                &mut config.halogen_frequency_penalty,
                path,
                value,
                "HALOGEN_FREQUENCY_PENALTY",
                "number"
            ),
            "HALOGEN_REPETITION_PENALTY" => set_number(
                &mut config.halogen_repetition_penalty,
                path,
                value,
                "HALOGEN_REPETITION_PENALTY",
                "number"
            ),
            _ => Ok(false)
        }
    }

    /// The response-policy booleans: schema handling and tool definitions.
    fn set_response_policy(
        config: &mut Config,
        key: &str,
        value: &str,
        path: &str
    ) -> Option<AppResult<bool>> {
        match key {
            "HALOGEN_SCHEMA_LENIENT" => Some(set_bool(
                &mut config.halogen_schema_lenient,
                path,
                value,
                "HALOGEN_SCHEMA_LENIENT"
            )),
            "HALOGEN_SCHEMA_INT_BOUNDS" => Some(set_bool(
                &mut config.halogen_schema_int_bounds,
                path,
                value,
                "HALOGEN_SCHEMA_INT_BOUNDS"
            )),
            "HALOGEN_TOOL_DEFER" => Some(set_bool(
                &mut config.halogen_tool_defer,
                path,
                value,
                "HALOGEN_TOOL_DEFER"
            )),
            _ => None
        }
    }

    /// Get a field from this group.
    #[must_use]
    pub fn get(config: &Config, key: &str) -> Option<String> {
        match key {
            "HALOGEN_MAX_TOKENS_CAP" => number_text(&config.halogen_max_tokens_cap),
            "HALOGEN_KEEPALIVE_TIMEOUT" => number_text(&config.halogen_keepalive_timeout),
            "HALOGEN_SSE_KEEPALIVE_S" => number_text(&config.halogen_sse_keepalive_s),
            "HALOGEN_RETRY_GRACE_S" => number_text(&config.halogen_retry_grace_s),
            "HALOGEN_QUEUE_TIMEOUT" => number_text(&config.halogen_queue_timeout),
            "HALOGEN_MAX_TOKENS_DEFAULT" => number_text(&config.halogen_max_tokens_default),
            "HALOGEN_TEMPERATURE" => number_text(&config.halogen_temperature),
            "HALOGEN_TOP_P" => number_text(&config.halogen_top_p),
            "HALOGEN_TOP_K" => number_text(&config.halogen_top_k),
            "HALOGEN_MIN_P" => number_text(&config.halogen_min_p),
            "HALOGEN_PRESENCE_PENALTY" => number_text(&config.halogen_presence_penalty),
            "HALOGEN_FREQUENCY_PENALTY" => number_text(&config.halogen_frequency_penalty),
            "HALOGEN_REPETITION_PENALTY" => number_text(&config.halogen_repetition_penalty),
            "HALOGEN_SCHEMA_LENIENT" => bool_text(&config.halogen_schema_lenient),
            "HALOGEN_SCHEMA_INT_BOUNDS" => bool_text(&config.halogen_schema_int_bounds),
            "HALOGEN_TOOL_DEFER" => bool_text(&config.halogen_tool_defer),
            _ => None
        }
    }
}
