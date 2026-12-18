// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The model a spec names, and the hints printed on start.

use crate::{
    config::Config,
    error::{AppError, AppResult},
    registry::models::ModelKey,
};

/// The model a spec names.
///
/// A prefix that matches several keys is rejected with the matches, so `qwen`
/// cannot sneak in once `qwen4-35b` exists.
///
/// # Errors
///
/// Returns an error when the spec names no model or is ambiguous.
pub fn resolve_model(spec: &str) -> AppResult<ModelKey> {
    let matches: Vec<ModelKey> = crate::registry::MODEL_KEYS
        .iter()
        .copied()
        .filter(|key| key.as_str().starts_with(spec))
        .collect();
    match matches.len() {
        1 => Ok(matches[0]),
        0 => Err(AppError::ModelNotFound {
            key: spec.to_string(),
        }),
        _ => Err(AppError::Generic {
            message: format!(
                "`{spec}` is ambiguous: {} — name the model in full",
                matches
                    .iter()
                    .map(ModelKey::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }),
    }
}

/// Print the hints that may matter once a start begins.
pub fn print_start_update_hints(config: &Config, model: ModelKey) {
    if let Some(verdict) = crate::registry::upstream::engine_update(config).available() {
        crate::cli::output::info(&verdict);
    }

    let freshness =
        crate::weights::freshness_for(config, model, &crate::registry::model_dir(model, config));
    if let Ok(Some(freshness)) = freshness
        && freshness == "changed"
    {
        crate::cli::output::info(
            "The model files changed upstream. Run: `xenon upgrade --models`",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spec_naming_no_model_is_not_found() {
        let error = resolve_model("zzz").expect_err("no key starts with zzz");
        assert!(matches!(error, AppError::ModelNotFound { .. }));
        assert_eq!(error.to_string(), "model not found in registry: zzz");
    }

    #[test]
    fn an_ambiguous_spec_names_the_matches() {
        let error = resolve_model("qwen").expect_err("several keys start with qwen");
        let message = error.to_string();
        assert!(message.contains("is ambiguous"), "{message}");
        assert!(message.contains("qwen27b"), "{message}");
    }
}
