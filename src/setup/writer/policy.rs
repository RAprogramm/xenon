// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The policy section writers of config.env.

use super::core::{write_commented_bool, write_commented_if_some};
use crate::config::Config;

/// The policy the server answers a request with.
///
/// # Arguments
///
/// * `content` — the file content to fill.
/// * `config` — the configuration to write.
pub fn write_policy_section(content: &mut String, config: &Config) {
    write_commented_if_some(
        content,
        "HALOGEN_MAX_TOKENS_CAP",
        config.halogen_max_tokens_cap,
    );
    write_commented_if_some(
        content,
        "HALOGEN_KEEPALIVE_TIMEOUT",
        config.halogen_keepalive_timeout,
    );
    write_commented_if_some(
        content,
        "HALOGEN_SSE_KEEPALIVE_S",
        config.halogen_sse_keepalive_s,
    );
    write_commented_if_some(
        content,
        "HALOGEN_RETRY_GRACE_S",
        config.halogen_retry_grace_s,
    );
    write_commented_if_some(
        content,
        "HALOGEN_QUEUE_TIMEOUT",
        config.halogen_queue_timeout,
    );
    write_commented_if_some(
        content,
        "HALOGEN_MAX_TOKENS_DEFAULT",
        config.halogen_max_tokens_default,
    );
    write_commented_if_some(content, "HALOGEN_TEMPERATURE", config.halogen_temperature);
    write_commented_if_some(content, "HALOGEN_TOP_P", config.halogen_top_p);
    write_commented_if_some(content, "HALOGEN_TOP_K", config.halogen_top_k);
    write_commented_if_some(content, "HALOGEN_MIN_P", config.halogen_min_p);
    write_commented_if_some(
        content,
        "HALOGEN_PRESENCE_PENALTY",
        config.halogen_presence_penalty,
    );
    write_commented_if_some(
        content,
        "HALOGEN_FREQUENCY_PENALTY",
        config.halogen_frequency_penalty,
    );
}

/// The thinking mode.
///
/// # Arguments
///
/// * `content` — the file content to fill.
/// * `config` — the configuration to write.
pub fn write_thinking_section(content: &mut String, config: &Config) {
    write_commented_if_some(
        content,
        "HALOGEN_REPETITION_PENALTY",
        config.halogen_repetition_penalty,
    );
    write_commented_bool(
        content,
        "HALOGEN_ENABLE_THINKING",
        config.halogen_enable_thinking,
    );
    write_commented_if_some(
        content,
        "HALOGEN_MAX_THINKING_TOKENS",
        config.halogen_max_thinking_tokens,
    );
    write_commented_if_some(
        content,
        "HALOGEN_THINKING_BUDGET_MESSAGE",
        config.halogen_thinking_budget_message.as_deref(),
    );
    write_commented_if_some(
        content,
        "HALOGEN_THINKING_ANSWER_ROOM",
        config.halogen_thinking_answer_room,
    );
    write_commented_if_some(
        content,
        "HALOGEN_DRAFTER_DEFAULT",
        config.halogen_drafter_default,
    );
    write_commented_if_some(content, "HALOGEN_SPEC_GROUP", config.halogen_spec_group);
    write_commented_if_some(content, "HALOGEN_PLD", config.halogen_pld.as_deref());
    write_commented_if_some(
        content,
        "HALOGEN_SPEC_ADAPT",
        config.halogen_spec_adapt.as_deref(),
    );
    write_commented_bool(content, "HALOGEN_GRAMMAR", config.halogen_grammar);
    write_commented_bool(content, "HALOGEN_STRICT_TOOLS", config.halogen_strict_tools);
    write_commented_bool(
        content,
        "HALOGEN_TOKENIZER_NATIVE",
        config.halogen_tokenizer_native,
    );
    write_commented_if_some(
        content,
        "HALOGEN_CHAT_TEMPLATE",
        config.halogen_chat_template.as_deref(),
    );
    write_commented_if_some(
        content,
        "HALOGEN_TEMPLATE_CHECK",
        config.halogen_template_check.as_deref(),
    );
    write_commented_if_some(
        content,
        "HALOGEN_CLIENT_MARKERS",
        config.halogen_client_markers.as_deref(),
    );
    content.push('\n');
}

/// The vision tower.
///
/// # Arguments
///
/// * `content` — the file content to fill.
/// * `config` — the configuration to write.
pub fn write_image_section(content: &mut String, config: &Config) {
    write_commented_if_some(
        content,
        "HALOGEN_VISION_MAX_PIXELS",
        config.halogen_vision_max_pixels,
    );
    content.push('\n');
}
