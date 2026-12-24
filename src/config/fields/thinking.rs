// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Thinking config fields — enable thinking, max thinking tokens, budget,
//! drafter, spec, grammar, tools, template.

use crate::{
    config::{
        Config,
        fields::{bool_text, number_text, set_bool, set_number, set_string, string_text}
    },
    error::AppResult
};

pub struct ThinkingFields;

impl ThinkingFields {
    /// The keys this group handles.
    #[must_use]
    pub const fn keys() -> &'static [&'static str] {
        &[
            "HALOGEN_ENABLE_THINKING",
            "HALOGEN_MAX_THINKING_TOKENS",
            "HALOGEN_THINK_PRESENCE_PENALTY",
            "HALOGEN_THINKING_BUDGET_MESSAGE",
            "HALOGEN_THINKING_ANSWER_ROOM",
            "HALOGEN_DRAFTER_DEFAULT",
            "HALOGEN_SPEC_GROUP",
            "HALOGEN_PLD",
            "HALOGEN_SPEC_ADAPT",
            "HALOGEN_GRAMMAR",
            "HALOGEN_STRICT_TOOLS",
            "HALOGEN_TOKENIZER_NATIVE",
            "HALOGEN_CHAT_TEMPLATE",
            "HALOGEN_TEMPLATE_CHECK",
            "HALOGEN_CLIENT_MARKERS"
        ]
    }

    /// Set a field in this group.
    ///
    /// # Errors
    ///
    /// Returns an error when the value does not fit the key.
    pub fn set(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
        match key {
            "HALOGEN_ENABLE_THINKING" => set_bool(
                &mut config.halogen_enable_thinking,
                path,
                value,
                "HALOGEN_ENABLE_THINKING"
            ),
            "HALOGEN_MAX_THINKING_TOKENS" => set_number(
                &mut config.halogen_max_thinking_tokens,
                path,
                value,
                "HALOGEN_MAX_THINKING_TOKENS",
                "u64"
            ),
            "HALOGEN_THINK_PRESENCE_PENALTY" => set_number(
                &mut config.halogen_think_presence_penalty,
                path,
                value,
                "HALOGEN_THINK_PRESENCE_PENALTY",
                "number"
            ),
            "HALOGEN_THINKING_BUDGET_MESSAGE" => Ok(set_string(
                &mut config.halogen_thinking_budget_message,
                value
            )),
            "HALOGEN_THINKING_ANSWER_ROOM" => set_number(
                &mut config.halogen_thinking_answer_room,
                path,
                value,
                "HALOGEN_THINKING_ANSWER_ROOM",
                "u64"
            ),
            "HALOGEN_DRAFTER_DEFAULT" => set_number(
                &mut config.halogen_drafter_default,
                path,
                value,
                "HALOGEN_DRAFTER_DEFAULT",
                "u8"
            ),
            "HALOGEN_SPEC_GROUP" => set_number(
                &mut config.halogen_spec_group,
                path,
                value,
                "HALOGEN_SPEC_GROUP",
                "u32"
            ),
            "HALOGEN_PLD" => Ok(set_string(&mut config.halogen_pld, value)),
            "HALOGEN_SPEC_ADAPT" => Ok(set_string(&mut config.halogen_spec_adapt, value)),
            "HALOGEN_GRAMMAR" => {
                set_bool(&mut config.halogen_grammar, path, value, "HALOGEN_GRAMMAR")
            }
            "HALOGEN_STRICT_TOOLS" => set_bool(
                &mut config.halogen_strict_tools,
                path,
                value,
                "HALOGEN_STRICT_TOOLS"
            ),
            "HALOGEN_TOKENIZER_NATIVE" => set_bool(
                &mut config.halogen_tokenizer_native,
                path,
                value,
                "HALOGEN_TOKENIZER_NATIVE"
            ),
            "HALOGEN_CHAT_TEMPLATE" => Ok(set_string(&mut config.halogen_chat_template, value)),
            "HALOGEN_TEMPLATE_CHECK" => Ok(set_string(&mut config.halogen_template_check, value)),
            "HALOGEN_CLIENT_MARKERS" => Ok(set_string(&mut config.halogen_client_markers, value)),
            _ => Ok(false)
        }
    }

    /// Get a field from this group.
    #[must_use]
    pub fn get(config: &Config, key: &str) -> Option<String> {
        match key {
            "HALOGEN_ENABLE_THINKING" => bool_text(&config.halogen_enable_thinking),
            "HALOGEN_MAX_THINKING_TOKENS" => number_text(&config.halogen_max_thinking_tokens),
            "HALOGEN_THINK_PRESENCE_PENALTY" => {
                number_text(&config.halogen_think_presence_penalty)
            }
            "HALOGEN_THINKING_BUDGET_MESSAGE" => {
                string_text(&config.halogen_thinking_budget_message)
            }
            "HALOGEN_THINKING_ANSWER_ROOM" => number_text(&config.halogen_thinking_answer_room),
            "HALOGEN_DRAFTER_DEFAULT" => number_text(&config.halogen_drafter_default),
            "HALOGEN_SPEC_GROUP" => number_text(&config.halogen_spec_group),
            "HALOGEN_PLD" => string_text(&config.halogen_pld),
            "HALOGEN_SPEC_ADAPT" => string_text(&config.halogen_spec_adapt),
            "HALOGEN_GRAMMAR" => bool_text(&config.halogen_grammar),
            "HALOGEN_STRICT_TOOLS" => bool_text(&config.halogen_strict_tools),
            "HALOGEN_TOKENIZER_NATIVE" => bool_text(&config.halogen_tokenizer_native),
            "HALOGEN_CHAT_TEMPLATE" => string_text(&config.halogen_chat_template),
            "HALOGEN_TEMPLATE_CHECK" => string_text(&config.halogen_template_check),
            "HALOGEN_CLIENT_MARKERS" => string_text(&config.halogen_client_markers),
            _ => None
        }
    }
}
