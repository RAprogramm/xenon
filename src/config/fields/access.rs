// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The readers and the writers of one setting: the parse from the text, the
//! set into the field, the text back out of it.

use std::path::PathBuf;

use crate::error::{AppError, AppResult};

/// Helper to parse a boolean value.
///
/// # Errors
///
/// Returns an error when the value is not one of the accepted words.
pub fn parse_bool(path: &str, raw: &str, field: &str) -> AppResult<bool> {
    match raw {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => Err(AppError::ConfigInvalid {
            path:   path.to_string(),
            reason: format!("{field} must be 1, true, yes, on, 0, false, no, or off, got: {raw}")
        })
    }
}

/// Helper to parse a numeric value.
///
/// # Errors
///
/// Returns an error when the value cannot be parsed.
pub fn parse_number<T: std::str::FromStr>(
    path: &str,
    raw: &str,
    field: &str,
    expected: &str
) -> AppResult<T> {
    raw.parse::<T>().map_err(|_| AppError::ConfigInvalid {
        path:   path.to_string(),
        reason: format!("{field} must be a {expected}, got: {raw}")
    })
}

/// Helper to set a string field.
#[must_use]
pub fn set_string(field: &mut Option<String>, value: &str) -> bool {
    *field = Some(value.to_string());
    true
}

/// Helper to set a [`PathBuf`] field.
#[must_use]
pub fn set_pathbuf(field: &mut Option<PathBuf>, value: &str) -> bool {
    *field = Some(PathBuf::from(value));
    true
}

/// Helper to set a numeric field.
///
/// # Errors
///
/// Returns an error when the value cannot be parsed.
pub fn set_number<T: std::str::FromStr + 'static>(
    field: &mut Option<T>,
    path: &str,
    raw: &str,
    field_name: &str,
    expected: &str
) -> AppResult<bool> {
    *field = Some(parse_number(path, raw, field_name, expected)?);
    Ok(true)
}

/// Helper to set a boolean field.
///
/// # Errors
///
/// Returns an error when the value is not one of the accepted words.
pub fn set_bool(
    field: &mut Option<bool>,
    path: &str,
    raw: &str,
    field_name: &str
) -> AppResult<bool> {
    *field = Some(parse_bool(path, raw, field_name)?);
    Ok(true)
}

/// The string field rendered as text.
#[must_use]
pub fn string_text(field: &Option<String>) -> Option<String> {
    field.clone()
}

/// The [`PathBuf`] field rendered as text.
#[must_use]
pub fn path_text(field: &Option<PathBuf>) -> Option<String> {
    field.as_ref().map(|v| v.display().to_string())
}

/// The numeric field rendered as text.
#[must_use]
pub fn number_text<T: ToString>(field: &Option<T>) -> Option<String> {
    field.as_ref().map(ToString::to_string)
}

/// The boolean field rendered as text.
#[must_use]
pub fn bool_text(field: &Option<bool>) -> Option<String> {
    field.as_ref().map(ToString::to_string)
}

/// The warning a setting that changes what the model answers earns.
///
/// The answer-changing opt-ins keep the attention cache in 8 bits, rescale
/// every position, widen the attended context, or reuse earlier work, so the
/// text the model writes is no longer the trained one. Every other key leaves
/// the answers alone and earns no warning. The returned line names the
/// setting and what it does to the answer.
///
/// # Arguments
///
/// * `key` — the setting that changed.
/// * `previous` — the value it held before, when it held one.
/// * `value` — the value it is set to now.
#[must_use]
pub fn answer_change_warning(key: &str, previous: Option<&str>, value: &str) -> Option<String> {
    if previous == Some(value) {
        return None;
    }
    let text = match key {
        "HALOGEN_KV8" => {
            "HALOGEN_KV8 keeps the attention cache in 8 bits: the answers stay close to the 16-bit ones but are not identical."
        }
        "HALOGEN_ROPE_YARN" => {
            "HALOGEN_ROPE_YARN rescales every position, short prompts included: a different model configuration, so the answers change."
        }
        "HALOGEN_INDEXER_BUDGET" => {
            "HALOGEN_INDEXER_BUDGET changes how much context each query attends: past the trained value, the answers are no longer identical."
        }
        "HALOGEN_COMPOSABLE_CONTEXT" => {
            "HALOGEN_COMPOSABLE_CONTEXT reuses work on repeated messages: a reused answer is close to the fresh one but not identical."
        }
        "HALOGEN_COMPOSABLE_CONTEXT_FLOOR" => {
            "HALOGEN_COMPOSABLE_CONTEXT_FLOOR is the smallest message that gets reused: change it and a different set of answers shifts."
        }
        "HALOGEN_COMPOSABLE_CONTEXT_BYTES" => {
            "HALOGEN_COMPOSABLE_CONTEXT_BYTES is the memory the retained messages fill: change it and a different number of answers shifts."
        }
        _ => return None
    };
    Some(text.to_string())
}
