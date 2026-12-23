// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The model a spec names, and the hints printed on start.

use crate::{
    cli::output::info,
    config::Config,
    error::{AppError, AppResult},
    registry::{LocalModel, local::load, model_dir, models::ModelKey, upstream::engine_update},
    weights::freshness_for
};

/// The model a spec names: a stock registry model or an added one.
#[derive(Debug, Clone)]
pub enum Target {
    /// A model of the stock registry.
    Stock(ModelKey),
    /// A model the user added from Hugging Face.
    Added(Box<LocalModel>)
}

impl Target {
    /// The name the commands carry the model by.
    #[must_use]
    pub fn name(&self) -> String {
        match self {
            Self::Stock(key) => key.to_string(),
            Self::Added(entry) => entry.model.key.clone()
        }
    }
}

/// The model a spec names.
///
/// A prefix that matches several keys is rejected with the matches, so `qwen`
/// cannot sneak in once `qwen4-35b` exists. The stock catalog is searched
/// first; the added-model catalog answers when no stock key matches.
///
/// # Errors
///
/// Returns an error when the spec names no model or is ambiguous.
pub fn resolve_model(spec: &str) -> AppResult<Target> {
    let matches: Vec<ModelKey> = crate::registry::MODEL_KEYS
        .iter()
        .copied()
        .filter(|key| key.as_str().starts_with(spec))
        .collect();
    match matches.len() {
        1 => Ok(Target::Stock(matches[0])),
        0 => resolve_added(spec),
        _ => Err(AppError::Generic {
            message: format!(
                "`{spec}` is ambiguous: {} — name the model in full",
                matches
                    .iter()
                    .map(ModelKey::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
    }
}

/// The added model a spec names, on the same prefix rules as the stock ones.
///
/// # Errors
///
/// Returns an error when no added model carries the name or several do.
fn resolve_added(spec: &str) -> AppResult<Target> {
    let matches: Vec<LocalModel> = load()
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| entry.model.key.starts_with(spec))
        .collect();
    match matches.len() {
        1 => matches
            .into_iter()
            .next()
            .map(|entry| Target::Added(Box::new(entry)))
            .ok_or_else(|| AppError::ModelNotFound {
                key: spec.to_string()
            }),
        0 => Err(AppError::ModelNotFound {
            key: spec.to_string()
        }),
        _ => Err(AppError::Generic {
            message: format!(
                "`{spec}` is ambiguous: {} — name the model in full",
                matches
                    .iter()
                    .map(|entry| entry.model.key.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
    }
}

/// Print the hints that may matter once a start begins.
pub fn print_start_update_hints(config: &Config, model: ModelKey) {
    if let Some(verdict) = engine_update(config).available() {
        info(&verdict);
    }
    let freshness = freshness_for(config, model, &model_dir(model, config));
    if let Ok(Some(freshness)) = freshness
        && freshness == "changed"
    {
        info("The model files changed upstream. Run: `xenon upgrade --models`");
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

    #[test]
    fn a_stock_key_resolves_to_a_stock_target() {
        let target = resolve_model("qwen3.8").expect("the stock key resolves");
        assert!(matches!(target, Target::Stock(ModelKey::Qwen)));
        assert_eq!(target.name(), "qwen3.8");
    }

    #[test]
    fn an_added_key_resolves_to_an_added_target() {
        let entry = LocalModel {
            task:  xenon_models::catalog::Task::Chat,
            model: crate::registry::upstream::UpstreamModel {
                key:         "swift-qwen4-35b-a3b-ht4-hgn".to_string(),
                label:       "Swift-Qwen4-35B-A3B-ht4-HGN".to_string(),
                hf_repo:     "someone/Swift-Qwen4-35B-A3B-ht4-HGN".to_string(),
                image_tag:   None,
                checkpoint:  Some("qwen4-35b-a3b-ht4.hgn".to_string()),
                context:     None,
                serve_model: None,
                files:       Vec::new()
            }
        };
        let target = Target::Added(Box::new(entry));
        assert_eq!(target.name(), "swift-qwen4-35b-a3b-ht4-hgn");
    }
}
